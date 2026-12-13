//! Owner process: streamed bytes, independent projection, local acceptance.

use crate::model::{self, Activation, CaseFile, join_all};
use crate::store::{self, Meter, Result};
use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::ingress::{Leaf, Scope, Summary};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FrameRecord {
    pub schema: String,
    pub scope: Scope,
    pub generation: u64,
    pub complete: bool,
    pub packets: usize,
    pub root: Summary,
    pub root_sha256: String,
    pub body_sha256: String,
    pub projection_sha256: String,
    pub independently_validated: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Pin {
    pub schema: String,
    pub generation: u64,
    pub policy: u64,
    pub root: Summary,
    pub root_sha256: String,
    pub index_sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Accept {
    pub schema: String,
    pub owner: u64,
    pub frame: String,
    pub activation: Activation,
    pub activation_sha256: String,
    pub authority_tag: String,
    pub root: Summary,
    pub root_sha256: String,
    pub body_sha256: String,
    pub policy: u64,
    pub epoch: u64,
    pub order: u64,
    pub pin_policy: Option<u64>,
}

pub fn read_case(dir: &Path, meter: &mut Meter) -> Result<CaseFile> {
    let path = if dir.join("case.json").exists() {
        dir.join("case.json")
    } else {
        dir.parent()
            .ok_or("case owner has no parent")?
            .join("case.json")
    };
    let case = store::parse(&meter.read(&path)?)?;
    model::validate_case(&case)?;
    Ok(case)
}

pub fn root_sha256(root: &Summary) -> String {
    sha256_hex(&root.wire())
}

pub fn projection_sha256(nodes: &[Summary]) -> Result<String> {
    let mut raw = Vec::with_capacity(nodes.len() * 64);
    for node in nodes {
        raw.extend_from_slice(&node.wire());
    }
    Ok(sha256_hex(&raw))
}

pub fn frame_dir(dir: &Path, frame: &str) -> PathBuf {
    dir.join(frame)
}

fn packet_path(dir: &Path, frame: &str, stripe: usize) -> PathBuf {
    frame_dir(dir, frame).join(format!("packets/{stripe:02}.bin"))
}

fn summary_path(dir: &Path, frame: &str, stripe: usize) -> PathBuf {
    frame_dir(dir, frame).join(format!("packets/{stripe:02}.summary"))
}

pub fn read_packets(dir: &Path, frame: &str, meter: Option<&mut Meter>) -> Result<Vec<Vec<u8>>> {
    let mut packets = Vec::new();
    if let Some(meter) = meter {
        for stripe in 0..model::K {
            let path = packet_path(dir, frame, stripe);
            match meter.read_opt(&path)? {
                Some(bytes) => packets.push(bytes),
                None => return Ok(packets),
            }
        }
        return Ok(packets);
    }
    for stripe in 0..model::K {
        let path = packet_path(dir, frame, stripe);
        match store::read_opt(&path)? {
            Some(bytes) => packets.push(bytes),
            None => return Ok(packets),
        }
    }
    Ok(packets)
}

struct Stream {
    frame: String,
    generation: u64,
    scope: Scope,
    stripe: Option<usize>,
    next: usize,
    file: Option<File>,
    leaf: Option<Leaf>,
    nodes: Vec<Summary>,
}

impl Stream {
    fn begin(&mut self, frame: &str, generation: u64) -> Result<()> {
        self.frame = frame.to_string();
        self.generation = generation;
        self.scope = model::scope(generation);
        self.stripe = None;
        self.next = 0;
        self.file = None;
        self.leaf = None;
        self.nodes.clear();
        Ok(())
    }
}

pub fn child(dir: &Path, index: &str) -> Result<()> {
    let owner: u64 = index.parse()?;
    let journal = dir.join("journal.jsonl");
    let mut meter = Meter::new(Some(journal))?;
    let case = read_case(dir, &mut meter)?;
    let mut stream = Stream {
        frame: String::new(),
        generation: 0,
        scope: model::scope(0),
        stripe: None,
        next: 0,
        file: None,
        leaf: None,
        nodes: Vec::new(),
    };
    let stdin = io::stdin();
    let mut out = io::stdout();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let command: Value = serde_json::from_str(&line)?;
        match command["op"].as_str().unwrap_or_default() {
            "begin" => {
                let frame = command["frame"].as_str().ok_or("missing frame")?;
                let generation = command["generation"].as_u64().ok_or("missing generation")?;
                store::ensure_dir(&frame_dir(dir, frame))?;
                store::ensure_dir(&frame_dir(dir, frame).join("packets"))?;
                stream.begin(frame, generation)?;
                meter.mark("begin", generation)?;
            }
            "stripe" => {
                let stripe = command["stripe"].as_u64().ok_or("missing stripe")? as usize;
                let start = command["start"].as_u64().ok_or("missing start")? as usize;
                if start != stripe * model::WIDTH || stripe >= model::K {
                    return Err("stripe start does not match the projection".into());
                }
                let frame = stream.frame.clone();
                let path = packet_path(dir, &frame, stripe);
                let file = OpenOptions::new().write(true).create_new(true).open(path)?;
                stream.file = Some(file);
                stream.stripe = Some(stripe);
                stream.next = start;
                stream.leaf = Some(Leaf::new(model::scope(stream.generation), start as u32));
                packet_ready(&mut out, stripe)?;
            }
            "piece" => {
                let text = command["data"].as_str().ok_or("missing piece")?;
                let piece = store::unhex(text)?;
                let stripe = stream.stripe.ok_or("piece without stripe")?;
                let file = stream.file.as_mut().ok_or("piece without packet")?;
                if stream.next + piece.len() > (stripe + 1) * model::WIDTH {
                    return Err("piece crosses its packet boundary".into());
                }
                meter.write_file(file, &piece)?;
                stream
                    .leaf
                    .as_mut()
                    .ok_or("piece without leaf")?
                    .push(&piece)?;
                stream.next += piece.len();
            }
            "end_stripe" => {
                let stripe = stream.stripe.take().ok_or("end without stripe")?;
                let mut file = stream.file.take().ok_or("end without packet")?;
                meter.sync_file(&mut file)?;
                drop(file);
                let summary = stream
                    .leaf
                    .take()
                    .ok_or("end without leaf")?
                    .finish()
                    .map_err(str::to_string)?;
                if stream.next != (stripe + 1) * model::WIDTH {
                    return Err("stripe ended before a complete packet".into());
                }
                let frame = stream.frame.clone();
                let bytes = summary.wire();
                meter.put(&summary_path(dir, &frame, stripe), &bytes)?;
                stream.nodes.push(summary);
                stream.next = 0;
                meter.ledger.packets += 1;
                meter.mark("stripe", stripe as u64)?;
                packet_done(&mut out, stripe)?;
            }
            "sync" => {
                if let Some(file) = stream.file.as_mut() {
                    meter.sync_file(file)?;
                }
                meter.mark("sync", stream.next as u64)?;
                writeln!(
                    out,
                    "{}",
                    json!({"event":"synced","stripe":stream.stripe,"next":stream.next})
                )?;
                out.flush()?;
            }
            "validate" => {
                let record = validate(dir, &stream, &mut meter)?;
                meter.mark("validate", record.packets as u64)?;
                if case.layout == model::Layout::Joined {
                    writeln!(
                        out,
                        "{}",
                        json!({"event":"ready","root_sha256":record.root_sha256})
                    )?;
                } else {
                    writeln!(out, "{}", json!({"event":"ready"}))?;
                }
                out.flush()?;
            }
            "pin" => {
                let record = validate(dir, &stream, &mut meter)?;
                let policy = command["policy"].as_u64().ok_or("missing pin policy")?;
                let pin = Pin {
                    schema: "qoredb-ingress/pin/v1".into(),
                    generation: record.generation,
                    policy,
                    root: record.root,
                    root_sha256: record.root_sha256.clone(),
                    index_sha256: record.projection_sha256.clone(),
                };
                meter.put(
                    &frame_dir(dir, "target").join("pin.json"),
                    &serde_json::to_vec(&pin)?,
                )?;
                meter.mark("pin", policy)?;
                writeln!(
                    out,
                    "{}",
                    json!({"event":"pinned","root_sha256":pin.root_sha256})
                )?;
                out.flush()?;
            }
            "commit" => {
                let frame = command["frame"].as_str().ok_or("missing frame")?;
                let activation: Activation = serde_json::from_value(command["activation"].clone())?;
                let expected = command["expected_root_sha256"]
                    .as_str()
                    .ok_or("missing expected root")?;
                let pin_policy = command["pin_policy"].as_u64();
                let accept = commit(
                    dir,
                    &case,
                    owner,
                    &CommitRequest {
                        frame,
                        activation: &activation,
                        expected_root: expected,
                        pin_policy,
                    },
                    &mut meter,
                )?;
                meter.mark("accept", accept.order)?;
                writeln!(
                    out,
                    "{}",
                    json!({"event":"accepted","root_sha256":accept.root_sha256,"activation_sha256":accept.activation_sha256})
                )?;
                out.flush()?;
            }
            "exit" => return Ok(()),
            other => return Err(format!("unknown owner command {other}").into()),
        }
    }
    Ok(())
}

fn packet_ready(out: &mut impl Write, stripe: usize) -> Result<()> {
    writeln!(out, "{}", json!({"event":"stripe","stripe":stripe}))?;
    out.flush()?;
    Ok(())
}

fn packet_done(out: &mut impl Write, stripe: usize) -> Result<()> {
    writeln!(out, "{}", json!({"event":"stripe_done","stripe":stripe}))?;
    out.flush()?;
    Ok(())
}

fn validate(dir: &Path, stream: &Stream, meter: &mut Meter) -> Result<FrameRecord> {
    let frame = stream.frame.clone();
    let packets = read_packets(dir, &frame, Some(meter))?;
    if packets.len() != model::K {
        return Err(format!("frame {frame} holds {} complete packets", packets.len()).into());
    }
    let rooted = model::root_packets(stream.generation, &packets)?;
    for (stripe, packet) in packets.iter().enumerate() {
        let expected = model::stripe(
            model::scope(stream.generation),
            (stripe * model::WIDTH) as u32,
            packet,
        )
        .map_err(str::to_string)?;
        if expected != rooted.leaf_roots[stripe] {
            return Err(format!("packet {stripe} disagrees with its written bytes").into());
        }
        let stored = meter.read(&summary_path(dir, &frame, stripe))?;
        if stored != expected.wire() {
            return Err(format!("packet {stripe} summary file changed").into());
        }
    }
    if stream.nodes.len() != model::K {
        return Err("streaming nodes are incomplete".into());
    }
    let streamed = join_all(stream.nodes.clone())?;
    if streamed != rooted.root {
        return Err("streamed projection disagrees with the written projection".into());
    }
    let data = model::concat(&packets).ok_or("incomplete packet set")?;
    let record = FrameRecord {
        schema: "qoredb-ingress/frame/v1".into(),
        scope: model::scope(stream.generation),
        generation: stream.generation,
        complete: true,
        packets: packets.len(),
        root: rooted.root,
        root_sha256: root_sha256(&rooted.root),
        body_sha256: sha256_hex(&data),
        projection_sha256: projection_sha256(&rooted.leaf_roots)?,
        independently_validated: true,
    };
    meter.put(
        &frame_dir(dir, &frame).join("frame.json"),
        &serde_json::to_vec(&record)?,
    )?;
    Ok(record)
}

struct CommitRequest<'a> {
    frame: &'a str,
    activation: &'a Activation,
    expected_root: &'a str,
    pin_policy: Option<u64>,
}

fn commit(
    dir: &Path,
    case: &CaseFile,
    owner: u64,
    request: &CommitRequest<'_>,
    meter: &mut Meter,
) -> Result<Accept> {
    let frame = request.frame;
    let activation = request.activation;
    let expected_root = request.expected_root;
    let pin_policy = request.pin_policy;
    let record: FrameRecord =
        store::parse(&meter.read(&frame_dir(dir, frame).join("frame.json"))?)?;
    if activation.object != case.target.activation.object {
        return Err("foreign object".into());
    }
    let expected_activation = match frame {
        "prior" => &case.prior.activation,
        "target" => &case.target.activation,
        _ => return Err("unknown frame".into()),
    };
    let (policy, epoch) = if frame == "prior" {
        (model::PRIOR_POLICY, model::PRIOR_EPOCH)
    } else {
        (case.current_policy, case.current_epoch)
    };
    let (pinned_generation, actual_pin_policy) = if frame == "target" && case.layout.pinned() {
        let pin: Pin = store::parse(&meter.read(&frame_dir(dir, "target").join("pin.json"))?)?;
        crate::evidence::check_pin(&pin, &record)?;
        if pin_policy != Some(pin.policy) {
            return Err("stale_policy".into());
        }
        (Some(pin.generation), Some(pin.policy))
    } else {
        (None, None)
    };
    model::guard_activation(
        activation,
        expected_activation,
        policy,
        epoch,
        &case.authorized_actors,
        pinned_generation,
    )?;
    if !record.complete
        || !record.independently_validated
        || record.packets != model::K
        || record.scope != model::scope(activation.generation)
        || record.generation != activation.generation
        || record.root.scope != record.scope
        || record.root.start != 0
        || record.root.len != model::BODY_BYTES as u32
        || record.root_sha256 != expected_root
        || root_sha256(&record.root) != expected_root
    {
        return Err("projection does not match the trusted root".into());
    }
    let tag = activation.authority_tag();
    let accept = Accept {
        schema: "qoredb-ingress/accept/v1".into(),
        owner,
        frame: frame.into(),
        activation: activation.clone(),
        activation_sha256: activation.sha256(),
        authority_tag: tag,
        root: record.root,
        root_sha256: record.root_sha256,
        body_sha256: record.body_sha256,
        policy,
        epoch,
        order: activation.order,
        pin_policy: actual_pin_policy,
    };
    let path = frame_dir(dir, frame).join("accept.json");
    let bytes = serde_json::to_vec(&accept)?;
    if let Some(previous) = meter.read_opt(&path)? {
        if previous != bytes {
            return Err("conflicting retry".into());
        }
    } else {
        meter.put(&path, &bytes)?;
    }
    Ok(accept)
}
