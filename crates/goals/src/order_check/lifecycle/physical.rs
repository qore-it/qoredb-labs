//! Bind the wire history to the sealed genesis and independently read frame charges.
use super::*;
use std::{collections::BTreeSet, fmt::Write};
use store::{Dir, Store};

mod store;

const MEMBERS: [&str; 4] = ["0", "1", "2", "learner"];
const NAMES: [&str; 4] = ["ledger", "view", "data/a", "data/b"];
const HEADS: [usize; 4] = [2, 2, 1, 1];
const FINAL: [usize; 4] = [11, 26, 4, 4];
type Files = [Store; 4];

pub(super) struct Seed {
    root: Dir,
    config: Value,
    members: Vec<Files>,
}

fn hex(id: [u8; 16]) -> String {
    id.iter().fold(String::new(), |mut out, b| {
        write!(&mut out, "{b:02x}").expect("string");
        out
    })
}

fn volumes(files: &Files) -> Value {
    json!([files[2].id, files[3].id])
}

fn stores(dir: &Dir, member: usize, live: bool) -> Result<Files> {
    let root = dir.sub(MEMBERS[member])?;
    let mut counts = if live && member < 2 { FINAL } else { HEADS };
    if member == 3 {
        counts[0] = 1;
    }
    let mut files = vec![];
    for (name, count) in NAMES.into_iter().zip(counts) {
        let leaf = root.sub(name)?;
        let s =
            store::read(&leaf, count).map_err(|e| bad(&format!("member {member}/{name}: {e}")))?;
        if !live {
            let [head, events, logical, _] = s.cost;
            require(
                leaf.manifest()?
                    == json!({
                        "format":"qoredb-backup","version":1,
                        "store":{"store_id":s.id,"head":head,"events":events,"logical_payload_bytes":logical,
                            "stored_frame_bytes":s.stored,"recovery_mode":"allocator_snapshot"},
                        "file":{"name":"store.qdb","physical_bytes":s.file_bytes,"sha256":s.file_sha256}
                    }),
                "seed manifest differs from audited bytes",
            )?;
        }
        files.push(s);
    }
    files
        .try_into()
        .map_err(|_| bad("incomplete physical member"))
}

impl Seed {
    pub(super) fn open(path: &Path, r: &data::Report) -> Result<Self> {
        let root = Dir::open(path)?;
        let package = root.sub("seed/members")?;
        let (config_text, head_text) = history::genesis_text(r.domain)?;
        let config: Value = serde_json::from_str(&config_text)?;
        let head: Value = serde_json::from_str(&head_text)?;
        let mut members = vec![];
        let mut ids = BTreeSet::from([r.domain]);
        let mut inventory = String::new();
        let mut costs = [0u64; 4];
        let mut bytes = 0;
        for (id, name) in MEMBERS.iter().enumerate() {
            let files = stores(&package, id, false)?;
            let voter = id < 3;
            let term = u8::from(voter);
            for (i, frame) in files[0].frames.iter().enumerate() {
                let expected = json!({"member":id,"config":config,"term":i,"head":head,
                    "accepted":null,"volumes":volumes(&files)});
                require(
                    frame.value("quorum/v1")? == expected,
                    "seed voter does not name this genesis",
                )?;
            }
            writeln!(inventory, "member {name} {id} {voter} {term} {head_text} 4").expect("string");
            for (store, s) in NAMES.iter().zip(&files) {
                require(
                    if *store == "view" {
                        s.id == r.domain
                    } else {
                        ids.insert(s.id)
                    },
                    "foreign domain or duplicate physical identity",
                )?;
                for (sum, n) in costs.iter_mut().zip(s.cost) {
                    *sum += n;
                }
                bytes += s.file_bytes;
                let [tx, events, logical, decoded] = s.cost;
                writeln!(
                    inventory,
                    "store {name}/{store} {} {} {} {} {tx} {events} {logical} {decoded}",
                    hex(s.id),
                    s.stored,
                    s.file_bytes,
                    s.file_sha256
                )
                .expect("string");
            }
            members.push(files);
        }
        let [tx, events, logical, decoded] = costs;
        let seal = format!(
            "qoredb-reference/backup-seal/v1\nconfig {config_text}\nhead {head_text}\nbytes {bytes}\nstores 16\ncosts {tx} {events} {logical} {decoded}\n{inventory}"
        );
        require(
            sha256_hex(seal.as_bytes()) == r.genesis_sha256,
            "physical genesis seal mismatch",
        )?;
        Ok(Self {
            root,
            config,
            members,
        })
    }

    pub(super) fn check_volumes(&self, observed: &[Option<Value>; 2]) -> Result<()> {
        for (i, actual) in observed.iter().enumerate() {
            require(
                actual.as_ref() == Some(&volumes(&self.members[i])),
                "wire volumes differ from sealed owners",
            )?;
        }
        Ok(())
    }

    pub(super) fn audit(&self, r: &data::Report) -> Result<Value> {
        let guarded = history::waves::expected(r.domain, order::wave::Shape::Guarded)?;
        let reply = history::waves::expected(r.domain, order::wave::Shape::Reply)?;
        let mut inventory = vec![];
        let mut frames = 0;
        let mut bytes = 0;
        for (i, s) in r.samples.iter().enumerate() {
            let dir = self.root.sub(&format!("history-{i:03}"))?;
            let expected = if s.base.case.shape == order::wave::Shape::Guarded {
                &guarded
            } else {
                &reply
            };
            for id in 0..4 {
                let files =
                    stores(&dir, id, true).map_err(|e| bad(&format!("history {i}: {e}")))?;
                for (idx, (actual, seed)) in files.iter().zip(&self.members[id]).enumerate() {
                    require(
                        actual.id == seed.id
                            && actual
                                .frames
                                .iter()
                                .zip(&seed.frames)
                                .all(|(a, b)| a.digest == b.digest),
                        "history does not extend sealed store",
                    )?;
                    frames += actual.frames.len();
                    bytes += actual.stored;
                    inventory.push((
                        i,
                        id,
                        NAMES[idx],
                        actual.file_bytes,
                        actual.file_sha256.clone(),
                    ));
                }
                if id < 2 {
                    verify_voter(s, expected, &self.config, id, &files)
                        .map_err(|e| bad(&format!("history {i}, voter {id}: {e}")))?;
                }
            }
        }
        Ok(
            json!({"genesis_stores":16,"history_stores":inventory.len(),"history_frames":frames,
            "history_frame_bytes":bytes,"inventory_sha256":digest_of(&inventory)?,
            "votes":r.samples.len()*6,"seals":r.samples.len()*6,"projections":r.samples.len()*6}),
        )
    }
}

fn vote_rows(run: &history::Run, slices: bool) -> Result<Vec<Value>> {
    if slices {
        waves::storage::q69_rows(run)
    } else {
        super::ledger::ballots(run, Arm::InlineSeal)
    }
}

fn verify_voter(
    s: &data::Sample,
    h: &history::waves::Expected,
    cfg: &Value,
    id: usize,
    files: &Files,
) -> Result<()> {
    use waves::storage::{certificates, state};
    let wave = &s.base.history;
    let slices = s.base.case.arm.slices();
    let [ledger, catalog, a, b] = files;
    let owners = volumes(files);
    let status = |g| state(wave, h, cfg, id, &owners, g);
    let check_promise = |seq: usize, g, term: u64| -> Result<()> {
        let mut row = status(g)?;
        row["term"] = json!(term);
        ledger.frames[seq - 1].check_write(seq as u64, &[super::ledger::put("quorum/v1", &row)?])
    };
    check_promise(3, 0, 2)?;
    let mut growth = [0, 0];
    for (g, run) in h.runs.iter().enumerate() {
        let mut accepted = status(g)?;
        accepted["accepted"] = json!({"term":2,"next":run.tip,"prefix":&run.heads[..7]});
        let mut rows = vote_rows(run, slices)?;
        let status_row = super::ledger::put("quorum/v1", &accepted)?;
        if !slices {
            rows.push(status_row.clone());
        }
        let mut proof = certificates(run)?;
        proof.push(super::ledger::put("quorum/v1", &status(g + 1)?)?);
        let seq = 4 + g * 2;
        let vote = &ledger.frames[seq - 1];
        let seal = &ledger.frames[seq];
        if slices {
            vote.check_q69_write(seq as u64, &rows, &status_row)?;
        } else {
            vote.check_write(seq as u64, &rows)?;
        }
        seal.check_write(seq as u64 + 1, &proof)?;
        let mark = &wave.steps[g].members[id];
        require(
            mark.ledger_sequence == seq as u64 && mark.vote_bytes == vote.len,
            "vote byte charge differs from physical acceptance frame",
        )?;
        growth[0] += vote.len + seal.len;
        for (j, frame) in catalog.frames[2 + 8 * g..10 + 8 * g].iter().enumerate() {
            require(
                frame.value("branches/v1/installed")? == run.heads[j]["digest"],
                "wrong applied catalog prefix",
            )?;
            growth[1] += frame.len;
        }
        for lane in [a, b] {
            let frame = &lane.frames[g + 1];
            require(
                frame
                    .events()
                    .all(|(key, body)| key == sha256_hex(body.as_bytes())),
                "wrong owner object digest",
            )?;
            growth[1] += frame.len;
        }
        let paid = s.drained[g][id];
        require(
            growth == [paid.ledger, paid.projection],
            "reported growth differs from stored frames",
        )?;
    }
    check_promise(10, 3, 3)?;
    check_promise(11, 3, 4)
}

#[cfg(test)]
mod tests;
