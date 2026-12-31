//! Tenon proposals: build, independent validation, publication and admission.
use super::codec::Capsule;
use super::derive::{Derived, NewFile, UseStats, derive_route};
use super::format::{
    ANSWER, Answer, FRONT, FileKind, FilePin, Leaf, LeafPin, MAX_GROUP, PivotFile, Prefix,
    ResidualFile, Result, need, pivot_name, residual_name, sha256, tape_seal, validate_interval,
    validate_route,
};
use super::gate::{Gate, Meter, Reader, Staged, Writer};
use super::lookup::lookup_name;
use super::store::{Phase, Store};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Insert,
    Group,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Interrupt {
    None,
    BeforeSwitch,
    AfterSwitch,
}

#[derive(Clone, Debug)]
pub struct TapeRec {
    pub ordinal: u64,
    pub record: [u8; ANSWER],
    pub seal: [u8; 32],
}

#[derive(Clone, Debug)]
pub struct Proposal {
    pub policy: u64,
    pub base_generation: u64,
    pub kind: Kind,
    pub prefix: Prefix,
    pub answers: Vec<Answer>,
    pub ordinals: Vec<u64>,
    pub new_route: Vec<LeafPin>,
    pub new_files: Vec<NewFile>,
    pub tape: Vec<TapeRec>,
    pub generation: u64,
    pub stats: UseStats,
    pub logical_pivots: u64,
    pub logical_residuals: u64,
}

#[derive(Debug)]
pub struct SubmitResult {
    pub kind: Kind,
    pub ordinal: u64,
    pub replay: bool,
    pub stats: UseStats,
}

fn answer_inputs(capsules: &[Capsule], gate: &Gate) -> Result<(Prefix, Vec<Answer>, Vec<u64>)> {
    need(
        !capsules.is_empty() && capsules.len() <= MAX_GROUP,
        "group cap",
    )?;
    need(
        usize::from(gate.reserved()) + capsules.len() <= FRONT,
        "ninth",
    )?;
    let first = gate.next_position()?;
    let mut prefix: Option<Prefix> = None;
    let mut answers = Vec::with_capacity(capsules.len());
    let mut ordinals = Vec::with_capacity(capsules.len());
    for (i, capsule) in capsules.iter().enumerate() {
        let answer = Answer::from_capsule(capsule)?;
        let this = Prefix::of(answer.scope, &answer.name);
        if let Some(previous) = prefix {
            need(previous == this, "wrong-prefix")?;
        } else {
            prefix = Some(this);
        }
        let ordinal = first.checked_add(i as u64).ok_or("position wrap")?;
        need(ordinal <= u64::MAX / ANSWER as u64, "file range")?;
        need(
            capsule.position == 0 || capsule.position == ordinal,
            "wrong-position",
        )?;
        answers.push(answer);
        ordinals.push(ordinal);
    }
    Ok((prefix.ok_or("empty-input")?, answers, ordinals))
}

pub fn build_batch(
    store: &Store,
    gate: &Gate,
    capsules: &[Capsule],
    m: &mut Meter,
) -> Result<Proposal> {
    let (prefix, answers, ordinals) = answer_inputs(capsules, gate)?;
    let kind = if capsules.len() == 1 {
        Kind::Insert
    } else {
        Kind::Group
    };
    let generation = gate.next_generation()?;
    let inputs: Vec<(Answer, u64)> = answers
        .iter()
        .copied()
        .zip(ordinals.iter().copied())
        .collect();
    let derived = derive_route(
        store,
        gate,
        prefix,
        &inputs,
        generation,
        Phase::Derivation,
        m,
    )?;
    let tape = answers
        .iter()
        .zip(ordinals.iter())
        .map(|(answer, ordinal)| {
            let record = answer.encode();
            TapeRec {
                ordinal: *ordinal,
                record,
                seal: tape_seal(*ordinal, &record),
            }
        })
        .collect();
    Ok(Proposal {
        policy: gate.policy(),
        base_generation: gate.generation(),
        kind,
        prefix,
        answers,
        ordinals,
        new_route: derived.new_route,
        new_files: derived.new_files,
        tape,
        generation,
        stats: derived.stats,
        logical_pivots: derived.logical_pivots,
        logical_residuals: derived.logical_residuals,
    })
}

fn decode_candidate_files(proposal: &Proposal) -> Result<BTreeMap<(u8, u16), NewFile>> {
    let mut map = BTreeMap::new();
    for file in &proposal.new_files {
        let name = match file.file.kind {
            FileKind::Pivot => {
                pivot_name(proposal.prefix, file.file.leaf, file.file.pin.generation)
            }
            FileKind::Residual => {
                residual_name(proposal.prefix, file.file.leaf, file.file.pin.generation)
            }
        };
        need(file.file.pin.name == name, "file-name")?;
        need(file.file.pin.bytes == file.raw.len() as u64, "file-length")?;
        need(sha256(&file.raw) == file.file.pin.digest, "file-digest")?;
        match file.file.kind {
            FileKind::Pivot => {
                let decoded = PivotFile::decode(&file.raw)?;
                need(
                    decoded.scope == proposal.prefix.scope
                        && decoded.high == proposal.prefix.high
                        && decoded.id == file.file.leaf
                        && decoded.generation == file.file.pin.generation,
                    "pivot-binding",
                )?;
            }
            FileKind::Residual => {
                let decoded = ResidualFile::decode(&file.raw)?;
                need(
                    decoded.scope == proposal.prefix.scope
                        && decoded.high == proposal.prefix.high
                        && decoded.id == file.file.leaf
                        && decoded.generation == file.file.pin.generation,
                    "residual-binding",
                )?;
                let leaf_pin = proposal
                    .new_route
                    .iter()
                    .find(|pin| pin.id == file.file.leaf)
                    .ok_or("missing-leaf")?;
                let mut leaf = Leaf::new(file.file.leaf, leaf_pin.pivot);
                for (i, slot) in decoded.slots.iter().enumerate() {
                    leaf.residuals[i] = Some(*slot);
                }
                leaf.validate()?;
                let at = proposal
                    .new_route
                    .iter()
                    .position(|pin| pin.id == file.file.leaf)
                    .ok_or("missing-leaf")?;
                let next = proposal.new_route.get(at + 1).map(|pin| pin.pivot.suffix);
                validate_interval(&leaf, next)?;
            }
        }
        let key = (file.file.kind as u8, file.file.leaf);
        need(map.insert(key, file.clone()).is_none(), "file-duplicate")?;
    }
    Ok(map)
}

pub fn validate_proposal(
    store: &Store,
    gate: &Gate,
    proposal: &Proposal,
    authoritative: &[Capsule],
    m: &mut Meter,
) -> Result<()> {
    need(proposal.policy == gate.policy(), "old-proposal")?;
    need(
        proposal.base_generation == gate.generation(),
        "old-proposal",
    )?;
    need(
        proposal.generation == gate.next_generation()?,
        "wrong-generation",
    )?;
    let (prefix, answers, ordinals) = answer_inputs(authoritative, gate)?;
    let kind = if authoritative.len() == 1 {
        Kind::Insert
    } else {
        Kind::Group
    };
    need(proposal.kind == kind, "wrong-kind")?;
    need(proposal.prefix == prefix, "wrong-prefix")?;
    need(
        proposal.answers == answers && proposal.ordinals == ordinals,
        "wrong-input",
    )?;
    validate_route(proposal.prefix, &proposal.new_route)?;
    let candidate = decode_candidate_files(proposal)?;
    let inputs: Vec<(Answer, u64)> = answers
        .iter()
        .copied()
        .zip(ordinals.iter().copied())
        .collect();
    let derived: Derived = derive_route(
        store,
        gate,
        prefix,
        &inputs,
        proposal.generation,
        Phase::Validation,
        m,
    )?;
    need(
        proposal.stats == derived.stats
            && proposal.logical_pivots == derived.logical_pivots
            && proposal.logical_residuals == derived.logical_residuals,
        "wrong-stats",
    )?;
    let expected: BTreeMap<(u8, u16), &NewFile> = derived
        .new_files
        .iter()
        .map(|file| ((file.file.kind as u8, file.file.leaf), file))
        .collect();
    need(candidate.len() == expected.len(), "file-set")?;
    for (key, file) in &candidate {
        let want = expected.get(key).ok_or("extra-file")?;
        need(
            file.file == want.file && file.raw == want.raw,
            "file-mismatch",
        )?;
    }
    need(proposal.new_route == derived.new_route, "placement")?;
    super::delta::verify(store, gate, proposal, &inputs, m)?;
    need(proposal.tape.len() == answers.len(), "tape-plan")?;
    for (i, tape) in proposal.tape.iter().enumerate() {
        let answer = answers[i];
        let ordinal = ordinals[i];
        let record = answer.encode();
        need(
            tape.ordinal == ordinal
                && tape.record == record
                && tape.seal == tape_seal(ordinal, &record),
            "wrong-tape",
        )?;
    }
    let (records, seals) = store.tape_lengths()?;
    need(
        records == gate.through() && seals == gate.through(),
        "old-tape",
    )?;
    m.validation_sets += 1;
    m.validation_members += derived.validation_members;
    Ok(())
}

fn changed_old_files(old: &[LeafPin], new: &[LeafPin]) -> Vec<FilePin> {
    let mut out = Vec::new();
    for leaf in old {
        if let Some(next) = new.iter().find(|pin| pin.id == leaf.id) {
            if leaf.pivot_pin != next.pivot_pin {
                out.push(leaf.pivot_pin.clone());
            }
            if leaf.residual_pin != next.residual_pin
                && let Some(pin) = &leaf.residual_pin
            {
                out.push(pin.clone());
            }
        } else {
            out.push(leaf.pivot_pin.clone());
            if let Some(pin) = &leaf.residual_pin {
                out.push(pin.clone());
            }
        }
    }
    out
}

pub fn publish_proposal(
    store: &Store,
    gate: &Gate,
    writer: &mut Writer,
    proposal: &Proposal,
    authoritative: &[Capsule],
    interrupt: Interrupt,
    m: &mut Meter,
) -> Result<SubmitResult> {
    store.check_writer(gate, writer, m)?;
    need(
        proposal.policy == writer.policy && proposal.policy == gate.policy(),
        "old-proposal",
    )?;
    need(
        proposal.base_generation == gate.generation(),
        "old-proposal",
    )?;
    validate_proposal(store, gate, proposal, authoritative, m)?;
    for file in &proposal.new_files {
        need(
            !store
                .path(&file.file.pin)
                .try_exists()
                .map_err(|_| "file stat")?,
            "occupied-file",
        )?;
    }
    let old_route = gate.route(proposal.prefix).unwrap_or_default();
    let old_files = changed_old_files(&old_route, &proposal.new_route);
    let new_files: Vec<_> = proposal
        .new_files
        .iter()
        .map(|file| file.file.clone())
        .collect();
    let tape: Vec<(u64, [u8; 32])> = proposal
        .tape
        .iter()
        .map(|tape| (tape.ordinal, tape.seal))
        .collect();
    gate.begin_staged(Staged {
        prefix: proposal.prefix,
        old_files: old_files.clone(),
        new_files: new_files.clone(),
        tape: tape.clone(),
        generation: proposal.generation,
        committed: false,
    })?;
    m.replacement_overlap_bytes += old_files.iter().map(|pin| pin.bytes).sum::<u64>()
        + proposal
            .new_files
            .iter()
            .map(|file| file.raw.len() as u64)
            .sum::<u64>();
    for file in &proposal.new_files {
        store.write_file(&file.file, &file.raw, m)?;
    }
    for tape in &proposal.tape {
        store.write_tape_append(tape.ordinal, &tape.record, &tape.seal, m)?;
    }
    if interrupt == Interrupt::BeforeSwitch {
        return Err("interrupted-before-switch");
    }
    gate.commit_staged(proposal.new_route.clone())?;
    m.carry_right += proposal.stats.carry_right;
    m.carry_left += proposal.stats.carry_left;
    m.new_leaves += proposal.stats.new_leaves;
    m.pass_incoming += proposal.stats.pass_incoming;
    m.moves += proposal.stats.moves;
    m.logical_pivots += proposal.logical_pivots;
    m.logical_residuals += proposal.logical_residuals;
    m.records_submitted += proposal.ordinals.len() as u64;
    if proposal.kind == Kind::Group {
        m.groups_submitted += 1;
    }
    if interrupt == Interrupt::AfterSwitch {
        return Err("interrupted-after-switch");
    }
    for pin in &old_files {
        store.retire_pin(pin, m)?;
    }
    gate.finish_clean();
    writer.generation = gate.generation();
    Ok(SubmitResult {
        kind: proposal.kind,
        ordinal: proposal.ordinals.last().copied().unwrap_or(gate.through()),
        replay: false,
        stats: proposal.stats,
    })
}

pub fn submit(
    store: &Store,
    gate: &Gate,
    writer: &mut Writer,
    capsule: &Capsule,
    interrupt: Interrupt,
    m: &mut Meter,
) -> Result<SubmitResult> {
    store.check_writer(gate, writer, m)?;
    let answer = Answer::from_capsule(capsule)?;
    let reader = Reader {
        generation: writer.generation,
        policy: writer.policy,
    };
    let inputs = std::slice::from_ref(capsule);
    if let Some(existing) = lookup_name(store, gate, &reader, answer.scope, &answer.name, m)? {
        let old = Answer::from_capsule(&existing)?;
        need(old.encode() == answer.encode(), "changed-intent")?;
        need(
            capsule.position == 0 || capsule.position == existing.position,
            "wrong-position",
        )?;
        return Ok(SubmitResult {
            kind: Kind::Insert,
            ordinal: existing.position,
            replay: true,
            stats: UseStats::default(),
        });
    }
    need(gate.reserved() < FRONT as u8, "ninth")?;
    let proposal = build_batch(store, gate, inputs, m)?;
    publish_proposal(store, gate, writer, &proposal, inputs, interrupt, m)
}

pub fn submit_group(
    store: &Store,
    gate: &Gate,
    writer: &mut Writer,
    capsules: &[Capsule],
    interrupt: Interrupt,
    m: &mut Meter,
) -> Result<SubmitResult> {
    store.check_writer(gate, writer, m)?;
    need(
        !capsules.is_empty() && capsules.len() <= MAX_GROUP,
        "group cap",
    )?;
    need(
        usize::from(gate.reserved()) + capsules.len() <= FRONT,
        "ninth",
    )?;
    let proposal = build_batch(store, gate, capsules, m)?;
    publish_proposal(store, gate, writer, &proposal, capsules, interrupt, m)
}
