use serde::{Deserialize, Serialize};

pub const SCHEMA: &str = "qoredb-goals/price-inputs/v1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inputs {
    pub schema: String,
    pub qualification_evidence: bool,
    pub file_sha256: String,
    pub wave_sha256: String,
    pub file_binary_sha256: String,
    pub wave_binary_sha256: String,
    pub domain: [u8; 16],
    pub physical_files: u64,
    pub gap_restored: u64,
    pub gap_refused: u64,
    pub local_best_ns: u64,
    pub windows: Vec<Window>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Window {
    pub shape: String,
    pub ordinal: usize,
    pub record_sha256: String,
    pub record_bytes: u64,
    pub useful_bytes: u64,
    pub committed: u64,
    pub probes: u64,
    pub steps: Vec<Hop>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hop {
    pub kind: String,
    pub request: u64,
    pub response: u64,
    pub withheld: u64,
    pub local: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub key: u8,
    pub position: u64,
    pub ordinal: usize,
    pub text: String,
}

impl Inputs {
    pub(super) fn validate(&self, docs: &[Vec<Document>]) -> super::Result<()> {
        use super::{check, is_sha256};
        check(
            self.schema == SCHEMA
                && !self.qualification_evidence
                && self.windows.len() == 10
                && docs.len() == 10
                && self.local_best_ns == 646_641
                && self.physical_files == 912
                && self.gap_restored == 54
                && self.gap_refused == 144
                && [
                    &self.file_sha256,
                    &self.wave_sha256,
                    &self.file_binary_sha256,
                    &self.wave_binary_sha256,
                ]
                .iter()
                .all(|s| is_sha256(s)),
            "wrong price evidence",
        )?;
        for (i, (w, items)) in self.windows.iter().zip(docs).enumerate() {
            let name = ["Open", "Guarded", "Reply", "Abandon"][i / 3];
            let slot = i % 3;
            let guarded = name == "Guarded" && slot != 0;
            let reply = name == "Reply" && slot != 0;
            let mut hops = vec![];
            if reply {
                hops.extend(["View", "Observe"]);
                hops.extend(["View"; 7]);
            }
            hops.extend(["Offer", "Publish", "LearnRun", "View", "Follow"]);
            check(
                w.shape == name
                    && w.ordinal == slot
                    && is_sha256(&w.record_sha256)
                    && w.record_bytes == if guarded { 20480 } else { 24576 }
                    && w.useful_bytes == if guarded { 9440 } else { 15104 }
                    && w.committed == if guarded { 5 } else { 8 }
                    && w.probes == if guarded { 4 } else { u64::from(reply) }
                    && w.steps.iter().map(|v| v.kind.as_str()).eq(hops),
                "unexpected indexed window or causal sequence",
            )?;
            check(
                items.len() == if guarded { 20 } else { 32 }
                    && items.iter().all(|d| {
                        d.text.len() == 472
                            && d.position > slot as u64 * 8
                            && d.position <= (slot as u64 + 1) * 8
                            && d.ordinal < 4
                    }),
                "unexpected selected payloads",
            )?;
            for h in &w.steps {
                check(
                    [h.request, h.response, h.local]
                        .iter()
                        .all(|v| (1..=1_048_576).contains(v))
                        && h.withheld
                            == if matches!(h.kind.as_str(), "Publish" | "LearnRun") {
                                0
                            } else {
                                h.request
                            },
                    "invalid unavailable-voter charge",
                )?;
            }
        }
        Ok(())
    }
}
