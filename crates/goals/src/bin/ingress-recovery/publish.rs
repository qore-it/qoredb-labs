//! Issuer process: stream bytes, compare compact roots, cut at a real boundary.

use crate::model::{self, Activation, Cut, Layout, Shape};
use crate::owner::{self, FrameRecord};
use crate::store::{self, Meter, Result};
use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::ingress::{Leaf, Summary};
use serde_json::{Value, json};
use std::fs::OpenOptions;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

const ASSEMBLY_PIECES: usize = 3 * model::PIECES + 2;

struct Owner {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Owner {
    fn send(&mut self, value: Value) -> Result<()> {
        writeln!(self.stdin, "{}", serde_json::to_string(&value)?)?;
        self.stdin.flush()?;
        Ok(())
    }
    fn wait(&mut self, event: &str) -> Result<Value> {
        loop {
            let mut line = String::new();
            if self.stdout.read_line(&mut line)? == 0 {
                return Err(format!("owner exited before {event}").into());
            }
            if line.trim().is_empty() {
                continue;
            }
            let value: Value = serde_json::from_str(&line)?;
            match value["event"].as_str() {
                Some(name) if name == event => return Ok(value),
                Some("error") => return Err(format!("owner error before {event}: {value}").into()),
                _ => {}
            }
        }
    }
}

struct Owners {
    a: Owner,
    b: Owner,
}

struct FrameOutcome {
    issuer: FrameRecord,
    a_root: Value,
    b_root: Value,
}

fn spawn_owner(dir: &Path, index: usize) -> Result<Owner> {
    let mut child = Command::new(std::env::current_exe()?)
        .arg("owner")
        .arg(dir)
        .arg(index.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()?;
    let stdin = child.stdin.take().ok_or("owner stdin")?;
    let stdout = BufReader::new(child.stdout.take().ok_or("owner stdout")?);
    Ok(Owner {
        child,
        stdin,
        stdout,
    })
}

fn packet_path(dir: &Path, frame: &str, stripe: usize) -> PathBuf {
    dir.join(frame).join(format!("packets/{stripe:02}.bin"))
}

fn own_packets(dir: &Path, frame: &str, meter: &mut Meter) -> Result<Vec<Vec<u8>>> {
    let mut packets = Vec::new();
    for stripe in 0..model::K {
        packets.push(meter.read(&packet_path(dir, frame, stripe))?);
    }
    Ok(packets)
}

fn stream(
    issuer: &Path,
    meter: &mut Meter,
    owners: &mut Owners,
    frame: &str,
    bytes: &[u8],
    generation: u64,
    limit: Option<usize>,
) -> Result<Option<FrameOutcome>> {
    let scope = model::scope(generation);
    let mut nodes: Vec<Summary> = Vec::with_capacity(model::K);
    let mut sent = 0usize;
    owners
        .a
        .send(json!({"op":"begin","frame":frame,"generation":generation}))?;
    owners
        .b
        .send(json!({"op":"begin","frame":frame,"generation":generation}))?;
    for stripe in 0..model::K {
        let start = stripe * model::WIDTH;
        let slice = &bytes[start..start + model::WIDTH];
        let mut leaf = Leaf::new(scope, start as u32);
        owners
            .a
            .send(json!({"op":"stripe","stripe":stripe,"start":start}))?;
        owners
            .b
            .send(json!({"op":"stripe","stripe":stripe,"start":start}))?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(packet_path(issuer, frame, stripe))?;
        for piece in slice.as_chunks::<{ model::PIECE }>().0 {
            owners
                .a
                .send(json!({"op":"piece","data":store::hex(piece)}))?;
            owners
                .b
                .send(json!({"op":"piece","data":store::hex(piece)}))?;
            meter.write_file(&mut file, piece)?;
            leaf.push(piece)?;
            sent += 1;
            if limit == Some(sent) {
                meter.sync_file(&mut file)?;
                drop(file);
                owners.a.send(json!({"op":"sync"}))?;
                owners.b.send(json!({"op":"sync"}))?;
                owners.a.wait("synced")?;
                owners.b.wait("synced")?;
                meter.mark("assembly_sync", sent as u64)?;
                return Ok(None);
            }
        }
        meter.sync_file(&mut file)?;
        drop(file);
        let summary = leaf.finish().map_err(str::to_string)?;
        meter.put(
            &issuer
                .join(frame)
                .join(format!("packets/{stripe:02}.summary")),
            &summary.wire(),
        )?;
        nodes.push(summary);
        owners.a.send(json!({"op":"end_stripe"}))?;
        owners.b.send(json!({"op":"end_stripe"}))?;
        meter.ledger.packets += 1;
        meter.mark("stripe", stripe as u64)?;
    }
    let packets = own_packets(issuer, frame, meter)?;
    let rooted = model::root_packets(generation, &packets)?;
    if model::join_all(nodes.clone())? != rooted.root {
        return Err("issuer streamed root disagrees with written packets".into());
    }
    let record = FrameRecord {
        schema: "qoredb-ingress/frame/v1".into(),
        scope,
        generation,
        complete: true,
        packets: model::K,
        root: rooted.root,
        root_sha256: owner::root_sha256(&rooted.root),
        body_sha256: sha256_hex(bytes),
        projection_sha256: owner::projection_sha256(&rooted.leaf_roots)?,
        independently_validated: true,
    };
    meter.put(
        &issuer.join(frame).join("frame.json"),
        &serde_json::to_vec(&record)?,
    )?;
    owners.a.send(json!({"op":"validate"}))?;
    owners.b.send(json!({"op":"validate"}))?;
    let a = owners.a.wait("ready")?;
    let b = owners.b.wait("ready")?;
    let a_root = a["root_sha256"].clone();
    let b_root = b["root_sha256"].clone();
    meter.mark("frame", record.root.count as u64)?;
    Ok(Some(FrameOutcome {
        issuer: record,
        a_root,
        b_root,
    }))
}

struct OwnerCommit<'a> {
    which: usize,
    frame: &'a str,
    activation: &'a Activation,
    expected_root: &'a str,
    pin_policy: Option<u64>,
}

fn commit_one(owners: &mut Owners, request: &OwnerCommit<'_>) -> Result<()> {
    let owner = if request.which == 0 {
        &mut owners.a
    } else {
        &mut owners.b
    };
    owner.send(json!({
        "op":"commit",
        "frame":request.frame,
        "activation":request.activation,
        "expected_root_sha256":request.expected_root,
        "pin_policy":request.pin_policy,
    }))?;
    let receipt = owner.wait("accepted")?;
    if receipt["root_sha256"] != request.expected_root
        || receipt["activation_sha256"] != request.activation.sha256()
    {
        return Err("owner receipt disagrees with the proposal".into());
    }
    Ok(())
}

fn reply_bytes(
    activation: &Activation,
    record: &FrameRecord,
    packets: &[Vec<u8>],
) -> Result<Vec<u8>> {
    Ok(serde_json::to_vec(&json!({
        "schema":"qoredb-ingress/reply/v1",
        "object":activation.object,
        "generation":activation.generation,
        "activation_sha256":activation.sha256(),
        "root_sha256":record.root_sha256,
        "answer":model::packets_answer(packets),
    }))?)
}

fn barrier(owners: &Owners) -> Result<()> {
    let mut out = io::stdout();
    writeln!(
        out,
        "{}",
        json!({"event":"boundary","owners":[owners.a.child.id(), owners.b.child.id()]})
    )?;
    out.flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Err("publisher crossed its commanded boundary uncut".into())
}

pub fn child(dir: &Path, layout_text: &str, cut_text: &str, shape_text: &str) -> Result<()> {
    let issuer = dir.join("issuer");
    let mut meter = Meter::new(Some(issuer.join("journal.jsonl")))?;
    let case = owner::read_case(dir, &mut meter)?;
    let layout = match layout_text {
        "Joined" => Layout::Joined,
        "Local" => Layout::Local,
        "Resident" => Layout::Resident,
        _ => return Err(format!("unknown layout {layout_text}").into()),
    };
    let cut = match cut_text {
        "Assembly" => Cut::Assembly,
        "Ready" => Cut::Ready,
        "One" => Cut::One,
        "Both" => Cut::Both,
        "Reply" => Cut::Reply,
        _ => return Err(format!("unknown cut {cut_text}").into()),
    };
    let shape = match shape_text {
        "Seam" => Shape::Seam,
        "Empty" => Shape::Empty,
        _ => return Err(format!("unknown shape {shape_text}").into()),
    };
    if case.layout != layout {
        return Err("layout differs from the case binding".into());
    }
    store::ensure_dir(&issuer)?;
    store::ensure_dir(&issuer.join("prior/packets"))?;
    store::ensure_dir(&issuer.join("target/packets"))?;
    let mut owners = Owners {
        a: spawn_owner(&dir.join("vA"), 0)?,
        b: spawn_owner(&dir.join("vB"), 1)?,
    };

    let prior = model::prior_bytes();
    let prior_packets = model::packet_slices(&prior)
        .iter()
        .map(|s| s.to_vec())
        .collect::<Vec<_>>();
    let prior_outcome = stream(
        &issuer,
        &mut meter,
        &mut owners,
        "prior",
        &prior,
        model::PRIOR_GENERATION,
        None,
    )?
    .ok_or("prior frame was cut")?;
    for which in 0..2 {
        commit_one(
            &mut owners,
            &OwnerCommit {
                which,
                frame: "prior",
                activation: &case.prior.activation,
                expected_root: &prior_outcome.issuer.root_sha256,
                pin_policy: None,
            },
        )?;
    }
    meter.mark("prior_ack", 1)?;
    let prior_reply_bytes = reply_bytes(
        &case.prior.activation,
        &prior_outcome.issuer,
        &prior_packets,
    )?;
    let prior_ack = json!({
        "schema":"qoredb-ingress/ack/v1",
        "object":case.prior.activation.object,
        "generation":case.prior.activation.generation,
        "activation_sha256":case.prior.activation.sha256(),
        "root_sha256":prior_outcome.issuer.root_sha256,
        "body_sha256":prior_outcome.issuer.body_sha256,
        "reply_sha256":sha256_hex(&prior_reply_bytes),
    });
    meter.put(
        &issuer.join("prior_ack.json"),
        &serde_json::to_vec(&prior_ack)?,
    )?;
    meter.put(&issuer.join("prior_reply.json"), &prior_reply_bytes)?;
    meter.mark("prior_stored", 1)?;

    let target = model::fixture(shape);
    let target_packets = model::packet_slices(&target)
        .iter()
        .map(|s| s.to_vec())
        .collect::<Vec<_>>();
    let limit = (cut == Cut::Assembly).then_some(ASSEMBLY_PIECES);
    let target_outcome = stream(
        &issuer,
        &mut meter,
        &mut owners,
        "target",
        &target,
        model::TARGET_GENERATION,
        limit,
    )?;
    let Some(target_outcome) = target_outcome else {
        return barrier(&owners);
    };
    let mut pin_policy = None;
    let mut pin_root = None;
    if layout.pinned() {
        let mut pin_roots = Vec::new();
        for owner in [&mut owners.a, &mut owners.b] {
            owner.send(json!({"op":"pin","policy":model::PRIOR_POLICY}))?;
            let pinned = owner.wait("pinned")?;
            pin_roots.push(
                pinned["root_sha256"]
                    .as_str()
                    .ok_or("pin root")?
                    .to_string(),
            );
        }
        if pin_roots[0] != target_outcome.issuer.root_sha256
            || pin_roots[1] != target_outcome.issuer.root_sha256
        {
            return Err("a pinned projection differs from the issuer projection".into());
        }
        pin_policy = Some(model::PRIOR_POLICY);
        pin_root = Some(pin_roots[0].clone());
    }
    let compact_ok = if layout == Layout::Joined {
        target_outcome.a_root == target_outcome.issuer.root_sha256
            && target_outcome.b_root == target_outcome.issuer.root_sha256
    } else {
        target_outcome.a_root.is_null() && target_outcome.b_root.is_null()
    };
    if !compact_ok {
        return Err("compact owner roots disagree".into());
    }
    let proposal = json!({
        "schema":"qoredb-ingress/proposal/v1",
        "layout":layout.name(),
        "scope":model::scope(model::TARGET_GENERATION),
        "activation":case.target.activation,
        "issuer_root":target_outcome.issuer.root,
        "issuer_root_sha256":target_outcome.issuer.root_sha256,
        "owner_a_compact": target_outcome.a_root,
        "owner_b_compact": target_outcome.b_root,
        "pin_policy":pin_policy,
        "pin_root_sha256":pin_root,
    });
    meter.put(
        &issuer.join("target_proposal.json"),
        &serde_json::to_vec(&proposal)?,
    )?;
    meter.mark("proposal", 1)?;
    if cut == Cut::Ready {
        return barrier(&owners);
    }

    let expected = target_outcome.issuer.root_sha256.clone();
    commit_one(
        &mut owners,
        &OwnerCommit {
            which: 0,
            frame: "target",
            activation: &case.target.activation,
            expected_root: &expected,
            pin_policy,
        },
    )?;
    if cut == Cut::One {
        return barrier(&owners);
    }
    commit_one(
        &mut owners,
        &OwnerCommit {
            which: 1,
            frame: "target",
            activation: &case.target.activation,
            expected_root: &expected,
            pin_policy,
        },
    )?;
    if cut == Cut::Both {
        return barrier(&owners);
    }
    let reply = reply_bytes(
        &case.target.activation,
        &target_outcome.issuer,
        &target_packets,
    )?;
    meter.put(&issuer.join("target_reply.json"), &reply)?;
    meter.mark("reply", 1)?;
    barrier(&owners)
}
