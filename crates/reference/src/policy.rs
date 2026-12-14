use crate::{Result, ns, save};
use qoredb::{CompressionPolicy, RuleCompression};
use qoredb_storage_ml::{self as ml, Model};
use serde::Serialize;
use serde_json::{Value, json};
use std::{path::Path, sync::Mutex, time::Instant};

const TRAIN: &[u8] = include_bytes!("../../storage-ml/fixtures/train_synthetic.jsonl");
const HELD: &[u8] = include_bytes!("../../storage-ml/fixtures/heldout_synthetic.jsonl");

pub fn calibrate(root: &Path) -> Result<Value> {
    let begin = Instant::now();
    let train = root.join("train.jsonl");
    let held = root.join("heldout.jsonl");
    save(&train, TRAIN)?;
    save(&held, HELD)?;
    let load = |p: &Path| ml::load_jsonl_frames(p).map_err(|e| e.to_string());
    let settings = ml::CalibrationConfig {
        provenance: ml::Provenance::SyntheticScreeningOnly,
        ..Default::default()
    };
    let (model, report) = ml::calibrate(&load(&train)?.frames, &load(&held)?.frames, &settings)
        .map_err(|e| e.to_string())?;
    let elapsed = ns(begin);
    let artifact = root.join("model.json");
    let raw = model.to_json().map_err(|e| e.to_string())?;
    save(&artifact, raw.as_bytes())?;
    let mut malformed: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    malformed["unexpected"] = json!(true);
    if Model::from_json(&malformed.to_string()).is_ok()
        || !Model::load(&artifact)
            .map_err(|e| e.to_string())?
            .is_screening_only()
    {
        return Err("model provenance or refusal invalid".into());
    }
    Ok(
        json!({"duration_ns":elapsed,"artifact_sha256":crate::sha(raw.as_bytes()),
        "train_sha256":crate::sha(TRAIN),"heldout_sha256":crate::sha(HELD),"invalid_refused":true,"report":report}),
    )
}

#[derive(Default, Clone, Serialize)]
pub struct Decisions {
    pub eligible: u64,
    pub inferred: u64,
    pub attempted: u64,
    pub withheld: u64,
    pub useful: u64,
    pub missed_savings: u64,
    pub retained_savings: u64,
    pub avoided_waste: u64,
    pub rule_fallbacks: u64,
    pub inference_ns: u64,
    pub measurement_ns: u64,
    pub failed_labels: u64,
}

#[derive(Default, Clone, Serialize)]
pub struct Meter {
    pub before: Decisions,
    pub shifted: Decisions,
    pub rolled_back: bool,
    pub after_shift: bool,
}

pub struct Policy {
    model: Option<Model>,
    cost: Mutex<Meter>,
}

impl Policy {
    pub fn new(artifact: Option<&Path>) -> Result<Self> {
        let model = artifact
            .map(Model::load)
            .transpose()
            .map_err(|e| e.to_string())?;
        if model.as_ref().is_some_and(|m| !m.is_screening_only()) {
            return Err("unexpected model profile".into());
        }
        Ok(Self {
            model,
            cost: Mutex::default(),
        })
    }
    pub fn shift(&self) {
        self.cost.lock().unwrap().after_shift = true;
    }
    pub fn rollback(&self) {
        if self.model.is_some() {
            self.cost.lock().unwrap().rolled_back = true;
        }
    }
    pub fn snapshot(&self) -> Result<Meter> {
        let m = self.cost.lock().map_err(|_| "lost policy counters")?;
        if m.before.failed_labels + m.shifted.failed_labels > 0 {
            return Err("unmeasured model action".into());
        }
        Ok(m.clone())
    }
}

impl CompressionPolicy for Policy {
    fn try_compress(&self, plain: &[u8]) -> bool {
        let mut cost = self.cost.lock().unwrap();
        let learned = self.model.as_ref().filter(|_| !cost.rolled_back);
        let m = if cost.after_shift {
            &mut cost.shifted
        } else {
            &mut cost.before
        };
        let start = Instant::now();
        let attempted = match learned {
            Some(p) if plain.len() <= p.max_trained_frame_bytes() => {
                m.inferred += 1;
                p.try_compress(plain)
            }
            _ => {
                m.rule_fallbacks += 1;
                RuleCompression.try_compress(plain)
            }
        };
        m.inference_ns += ns(start);
        m.eligible += 1;
        m.attempted += u64::from(attempted);
        m.withheld += u64::from(!attempted);
        let start = Instant::now();
        match ml::measure(plain) {
            Ok(measurement) if measurement.worth_attempting() => {
                if attempted {
                    m.useful += 1;
                    m.retained_savings += measurement.savings_bytes as u64;
                } else {
                    m.missed_savings += measurement.savings_bytes as u64;
                }
            }
            Ok(_) => m.avoided_waste += u64::from(!attempted),
            Err(_) => m.failed_labels += 1,
        }
        m.measurement_ns += ns(start);
        attempted
    }
}
