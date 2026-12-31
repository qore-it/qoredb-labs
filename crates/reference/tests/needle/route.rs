//! Needle proposal types, build entry points, staged publication and submission.
use super::codec::Capsule;
use super::fold;
use super::format::{
    ANSWER, Answer, FileKind, FilePin, High, MAX_BATCH, Result, SEAL, capsule_answer,
    capsule_arena, need,
};
use super::gate::{Gate, Meter, Reader, Staged, Writer};
use super::lookup::lookup_name;
use super::store::Store;
use super::validate::validate_proposal;
use serde::Serialize;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Bootstrap,
    Append,
    Fold,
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
    pub seal: [u8; SEAL],
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct BatchStats {
    pub inputs: usize,
    pub distinct_sources: usize,
    pub new_rules: usize,
    pub new_pages: usize,
    pub dest_page: u32,
    pub failed_coordinates: u64,
    pub max_coordinate: u16,
    pub max_failed: u16,
    pub fold_members: u64,
    pub fold_old_pages: u64,
    pub fold_new_pages: u64,
}

#[derive(Clone, Debug)]
pub struct NewFile {
    pub kind: FileKind,
    pub pin: FilePin,
    pub raw: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Proposal {
    pub policy: u64,
    pub base_generation: u64,
    pub arena: High,
    pub kind: Kind,
    pub answers: Vec<Answer>,
    pub ordinals: Vec<u64>,
    pub new_files: Vec<NewFile>,
    pub new_route: FilePin,
    pub tape: Vec<TapeRec>,
    pub old_files: Vec<FilePin>,
    pub generation: u64,
    pub stats: BatchStats,
}

#[derive(Debug)]
pub struct SubmitResult {
    pub kind: Kind,
    pub ordinal: u64,
    pub replay: bool,
    pub stats: BatchStats,
}

pub fn answer_inputs(capsules: &[Capsule], gate: &Gate) -> Result<(High, Vec<Answer>, Vec<u64>)> {
    need(
        !capsules.is_empty() && capsules.len() <= MAX_BATCH,
        "group cap",
    )?;
    need(
        usize::from(gate.reserved()) + capsules.len() <= MAX_BATCH,
        "ninth",
    )?;
    let first = gate.next_position()?;
    let mut arena: Option<High> = None;
    let mut names = BTreeSet::new();
    let mut answers = Vec::with_capacity(capsules.len());
    let mut ordinals = Vec::with_capacity(capsules.len());
    for (i, capsule) in capsules.iter().enumerate() {
        let answer = capsule_answer(capsule)?;
        let this = capsule_arena(capsule)?;
        if let Some(prev) = arena {
            need(prev == this, "mixed-arena")?;
        } else {
            arena = Some(this);
        }
        need(names.insert(answer.name), "duplicate-input")?;
        let ordinal = first.checked_add(i as u64).ok_or("position wrap")?;
        need(ordinal <= u64::MAX / ANSWER as u64, "file range")?;
        need(
            capsule.position == 0 || capsule.position == ordinal,
            "wrong-position",
        )?;
        answers.push(answer);
        ordinals.push(ordinal);
    }
    Ok((arena.ok_or("empty-input")?, answers, ordinals))
}

pub use super::derive::build_batch;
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
                .path(&file.pin)
                .try_exists()
                .map_err(|_| "file stat")?,
            "occupied-file",
        )?;
    }
    let new_pins: Vec<FilePin> = proposal.new_files.iter().map(|f| f.pin.clone()).collect();
    let tape: Vec<(u64, [u8; SEAL])> = proposal.tape.iter().map(|t| (t.ordinal, t.seal)).collect();
    let route = super::format::RouteFile::decode(
        &proposal
            .new_files
            .iter()
            .find(|f| f.kind == FileKind::Route)
            .ok_or("missing route")?
            .raw,
    )?;
    gate.begin_staged(Staged {
        arena: proposal.arena,
        footprint: (route.live_pages() as u16, route.rule_count),
        old_files: proposal.old_files.clone(),
        new_files: new_pins,
        new_route: proposal.new_route.clone(),
        tape: tape.clone(),
        generation: proposal.generation,
        committed: false,
    })?;
    m.replacement_overlap_bytes += proposal.old_files.iter().map(|p| p.bytes).sum::<u64>()
        + proposal
            .new_files
            .iter()
            .map(|f| f.raw.len() as u64)
            .sum::<u64>();
    for file in &proposal.new_files {
        store.write_file(file.kind, &file.pin, &file.raw, m)?;
    }
    for tape in &proposal.tape {
        store.write_tape_append(tape.ordinal, &tape.record, &tape.seal, m)?;
    }
    if interrupt == Interrupt::BeforeSwitch {
        return Err("interrupted-before-switch");
    }
    gate.commit_staged(proposal.arena, proposal.new_route.clone())?;
    match proposal.kind {
        Kind::Fold => m.folds_completed += 1,
        _ => {
            m.logical_rules += proposal.stats.new_rules as u64;
            m.logical_inputs += proposal.answers.len() as u64;
            m.batches_submitted += 1;
            m.failed_coordinates += proposal.stats.failed_coordinates;
            m.max_failed_coordinate = m
                .max_failed_coordinate
                .max(proposal.stats.max_failed as u64);
            m.max_coordinate = m.max_coordinate.max(proposal.stats.max_coordinate as u64);
        }
    }
    m.records_submitted += proposal.ordinals.len() as u64;
    if interrupt == Interrupt::AfterSwitch {
        return Err("interrupted-after-switch");
    }
    for pin in &proposal.old_files {
        store.retire_pin(pin, m)?;
    }
    gate.finish_clean();
    writer.generation = gate.generation();
    Ok(SubmitResult {
        kind: proposal.kind,
        ordinal: proposal.ordinals.last().copied().unwrap_or(gate.through()),
        replay: false,
        stats: proposal.stats.clone(),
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
    let answer = capsule_answer(capsule)?;
    let arena = capsule_arena(capsule)?;
    let reader = Reader {
        generation: writer.generation,
        policy: writer.policy,
    };
    if let Some(existing) = lookup_name(store, gate, &reader, capsule.scope, &capsule.name, m)? {
        let old = Answer::from_capsule(&existing)?;
        need(old.encode() == answer.encode(), "changed-intent")?;
        need(
            capsule.position == 0 || capsule.position == existing.position,
            "wrong-position",
        )?;
        return Ok(SubmitResult {
            kind: Kind::Append,
            ordinal: existing.position,
            replay: true,
            stats: BatchStats::default(),
        });
    }
    need(gate.reserved() < MAX_BATCH as u8, "ninth")?;
    loop {
        match build_batch(store, gate, std::slice::from_ref(capsule), m) {
            Err("fold required") => {
                fold::fold_arena(store, gate, writer, arena, Interrupt::None, m)?;
            }
            Ok(proposal) => {
                return publish_proposal(
                    store,
                    gate,
                    writer,
                    &proposal,
                    std::slice::from_ref(capsule),
                    interrupt,
                    m,
                );
            }
            Err(error) => return Err(error),
        }
    }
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
        !capsules.is_empty() && capsules.len() <= MAX_BATCH,
        "group cap",
    )?;
    need(
        usize::from(gate.reserved()) + capsules.len() <= MAX_BATCH,
        "ninth",
    )?;
    let arena = capsule_arena(&capsules[0])?;
    for capsule in capsules {
        need(capsule_arena(capsule)? == arena, "mixed-arena")?;
    }
    loop {
        match build_batch(store, gate, capsules, m) {
            Err("fold required") => {
                fold::fold_arena(store, gate, writer, arena, Interrupt::None, m)?;
            }
            Ok(proposal) => {
                return publish_proposal(store, gate, writer, &proposal, capsules, interrupt, m);
            }
            Err(error) => return Err(error),
        }
    }
}
