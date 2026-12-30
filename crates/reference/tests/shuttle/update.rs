//! Fixed b=8,d=2 routing, in-place changed-cell application and bounded journal.
use super::codec::Capsule;
use super::files::{
    Meter, Store, install_selector, leaf_path, read_at, read_cell_value, read_tape_raw,
    stage_selector, tape_lengths, write_at_sync, write_selector_atomic,
};
use super::format::{ANSWER, Answer, FRONT, Result, Selector, need, tape_seal};
use super::gate::{Gate, Reader, Writer};
use super::journal::{Journal, remove_journal};
use super::lookup::scoped;
use std::fs::{self, File, OpenOptions};
use std::os::unix::fs::FileExt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Interrupt {
    None,
    BeforeSelector,
    AfterSelector,
}

use super::route::{Plan, SubmitResult, UseStats, Validation, build_plan, derive, encode_new_leaf};

fn validate(
    store: &Store,
    old: &Selector,
    plan: &Plan,
    answer: Answer,
    m: &mut Meter,
) -> Result<Validation> {
    need(plan.before_digest == old.digest()?, "wrong-before")?;
    need(plan.ordinal == old.through + 1, "wrong-ordinal")?;
    let (records, seals) = tape_lengths(&store.dir)?;
    need(
        records == old.through && seals == old.through,
        "old tape length",
    )?;
    let mut local = Meter::default();
    let expected = derive(&store.dir, old, answer, old.through + 1, &mut local);
    m.validation_read_bytes += local.data_read_bytes
        + local.proof_read_bytes
        + local.header_read_bytes
        + local.tape_read_bytes;
    m.validation_leaf_reads += local.data_reads;
    m.validation_tape_reads += local.tape_reads;
    m.validation_cell_reads += local.data_reads + local.proof_reads;
    let expected = expected?;
    need(plan.after.blocks == expected.after.blocks, "wrong-blocks")?;
    need(plan.after.epoch == expected.after.epoch, "wrong-epoch")?;
    need(plan.after.prev == expected.after.prev, "wrong-prev")?;
    need(
        plan.after.through == expected.after.through,
        "wrong-through",
    )?;
    need(
        plan.after.reserved == expected.after.reserved,
        "wrong-reserved",
    )?;
    need(
        plan.after.next_leaf == expected.after.next_leaf,
        "wrong-next-leaf",
    )?;
    plan.after.check()?;
    need(plan.changes == expected.changes, "wrong-interval")?;
    let expected_new = expected.new_leaf.as_ref().map(encode_new_leaf);
    need(plan.new_leaf == expected_new, "wrong-new-leaf")?;
    need(plan.after.leaves == expected.after.leaves, "wrong-route")?;
    let expected_record = answer.encode();
    need(
        plan.record == expected_record
            && plan.record_seal == tape_seal(old.through + 1, &expected_record),
        "wrong-tape",
    )?;
    need(plan.stats == expected.stats, "wrong-stats")?;
    need(plan.touched == expected.touched, "wrong-touched")?;
    let mut interval = Meter::default();
    let valid = super::interval::check(&store.dir, old, plan, answer, &mut interval);
    m.validation_read_bytes +=
        interval.data_read_bytes + interval.proof_read_bytes + interval.header_read_bytes;
    m.validation_leaf_reads += interval.data_reads;
    m.validation_cell_reads += interval.data_reads + interval.proof_reads;
    valid?;
    Ok(Validation {
        touched: expected.touched,
        leaf_loads: local.data_reads,
        tape_reads: local.tape_reads,
    })
}

fn replay_or_conflict(
    store: &Store,
    gate: &Gate,
    writer: &Writer,
    answer: Answer,
    m: &mut Meter,
) -> Result<Option<u64>> {
    let reader = Reader {
        digest: writer.digest,
        epoch: writer.epoch,
        policy: writer.policy,
    };
    if let Some(existing) = scoped(store, gate, &reader, answer.scope, &answer.name, m)? {
        let old = Answer::from_capsule(&existing)?;
        need(old.encode() == answer.encode(), "changed-intent")?;
        return Ok(Some(existing.position));
    }
    Ok(None)
}

pub fn stage_plan(
    store: &Store,
    gate: &Gate,
    writer: &Writer,
    capsule: &Capsule,
    m: &mut Meter,
) -> Result<Plan> {
    let selector = store.check_writer(gate, writer, m)?;
    let answer = Answer::from_capsule(capsule)?;
    if replay_or_conflict(store, gate, writer, answer, m)?.is_some() {
        return Err("existing");
    }
    build_plan(store, &selector, answer, m)
}

pub fn publish_plan(
    store: &Store,
    gate: &Gate,
    writer: &mut Writer,
    plan: &Plan,
    capsule: &Capsule,
    interrupt: Interrupt,
    m: &mut Meter,
) -> Result<SubmitResult> {
    let answer = Answer::from_capsule(capsule)?;
    let selector = store.check_writer(gate, writer, m)?;
    need(plan.before_digest == writer.digest, "wrong-before")?;
    need(plan.policy == writer.policy, "old-owner")?;
    let validation = validate(store, &selector, plan, answer, m)?;
    need(
        capsule.position == 0 || capsule.position == plan.ordinal,
        "wrong input ordinal",
    )?;
    if let Some((id, _, _)) = &plan.new_leaf {
        need(
            !leaf_path(&store.dir, *id)
                .try_exists()
                .map_err(|_| "new leaf stat")?,
            "occupied new leaf",
        )?;
    }
    let after_digest = plan.after.digest()?;
    let mut changes = Vec::with_capacity(plan.changes.len());
    for c in &plan.changes {
        let path = leaf_path(&store.dir, c.leaf);
        let len = c.value_len();
        let actual = read_cell_value(&path, c.value_offset(), len)?;
        need(actual.as_slice() == c.before_value(), "before value")?;
        let mut seal = [0u8; 32];
        read_at(&path, c.seal_offset(), &mut seal)?;
        need(seal == c.before_seal, "before seal")?;
        m.journal_read_bytes += (len + 32) as u64;
        changes.push(c.clone());
    }
    let journal = Journal {
        before_selector: plan.before_digest,
        after_selector: after_digest,
        new_leaf: plan.new_leaf.as_ref().map(|(id, _, digest)| (*id, *digest)),
        old_tape_len: plan.ordinal - 1,
        new_tape_len: plan.ordinal,
        new_record: plan.record,
        new_seal: plan.record_seal,
        changes,
    };
    store.write_journal(&journal, m)?;
    if let Some((id, bytes, _)) = &plan.new_leaf {
        let path = leaf_path(&store.dir, *id);
        let f = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|_| "new leaf create")?;
        FileExt::write_all_at(&f, bytes, 0).map_err(|_| "new leaf write")?;
        f.sync_all().map_err(|_| "new leaf sync")?;
        File::open(store.dir.join("leaves"))
            .and_then(|d| d.sync_all())
            .map_err(|_| "leaves sync")?;
        let read = fs::read(&path).map_err(|_| "new leaf readback")?;
        need(read == *bytes, "new leaf readback")?;
        m.new_leaf_writes += 1;
        m.new_leaf_write_bytes += bytes.len() as u64;
        m.new_leaf_readback_bytes += read.len() as u64;
    }
    for c in &plan.changes {
        let path = leaf_path(&store.dir, c.leaf);
        let after = c.after_value();
        write_at_sync(&path, c.value_offset(), after)?;
        write_at_sync(&path, c.seal_offset(), &c.after_seal)?;
        let mut read = vec![0u8; after.len()];
        read_at(&path, c.value_offset(), &mut read)?;
        need(read.as_slice() == after, "cell readback value")?;
        let mut seal = [0u8; 32];
        read_at(&path, c.seal_offset(), &mut seal)?;
        need(seal == c.after_seal, "cell readback seal")?;
        m.data_writes += 1;
        m.data_write_bytes += after.len() as u64;
        m.data_readback_bytes += read.len() as u64;
        m.proof_writes += 1;
        m.proof_write_bytes += 32;
        m.proof_readback_bytes += 32;
    }
    let off = (plan.ordinal - 1) * ANSWER as u64;
    write_at_sync(&super::files::tape_path(&store.dir), off, &plan.record)?;
    write_at_sync(
        &super::files::tape_seal_path(&store.dir),
        (plan.ordinal - 1) * 32,
        &plan.record_seal,
    )?;
    let (read_record, read_seal) = read_tape_raw(&store.dir, plan.ordinal)?;
    need(
        read_record == plan.record && read_seal == plan.record_seal,
        "tape readback",
    )?;
    m.tape_writes += 1;
    m.tape_write_bytes += (ANSWER + 32) as u64;
    m.tape_readback_bytes += (ANSWER + 32) as u64;
    let staged = stage_selector(&store.dir, &plan.after, m)?;
    need(staged == after_digest, "selector digest")?;
    m.carry_right += plan.stats.carry_right;
    m.carry_left += plan.stats.carry_left;
    m.new_siblings += plan.stats.new_siblings;
    m.pass_incoming += plan.stats.pass_incoming;
    m.changed_cells += plan.changes.len() as u64;
    if interrupt == Interrupt::BeforeSelector {
        return Err("interrupted-before-selector");
    }
    install_selector(&store.dir, m)?;
    gate.selected(after_digest);
    if interrupt == Interrupt::AfterSelector {
        return Err("interrupted-after-selector");
    }
    remove_journal(&store.dir, m)?;
    gate.journal(None);
    writer.digest = after_digest;
    writer.epoch = plan.after.epoch;
    Ok(SubmitResult {
        ordinal: plan.ordinal,
        replay: false,
        stats: plan.stats,
        validation,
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
    let selector = store.check_writer(gate, writer, m)?;
    let answer = Answer::from_capsule(capsule)?;
    if let Some(ordinal) = replay_or_conflict(store, gate, writer, answer, m)? {
        need(
            capsule.position == 0 || capsule.position == ordinal,
            "wrong input ordinal",
        )?;
        return Ok(SubmitResult {
            ordinal,
            replay: true,
            stats: UseStats::default(),
            validation: Validation::default(),
        });
    }
    let plan = build_plan(store, &selector, answer, m)?;
    publish_plan(store, gate, writer, &plan, capsule, interrupt, m)
}

pub fn prospective_reserve(
    store: &Store,
    gate: &Gate,
    writer: &mut Writer,
    count: u8,
    m: &mut Meter,
) -> Result<()> {
    let selector = store.check_writer(gate, writer, m)?;
    let next = selector.reserved.checked_add(count).ok_or("ninth")?;
    need(next <= FRONT as u8, "ninth")?;
    let mut after = selector.clone();
    after.epoch = selector.epoch.checked_add(1).ok_or("epoch wrap")?;
    after.prev = writer.digest;
    after.reserved = next;
    after.check()?;
    let digest = write_selector_atomic(&store.dir, &after, m)?;
    gate.selected(digest);
    writer.digest = digest;
    writer.epoch = after.epoch;
    Ok(())
}

pub fn prospective_release(
    store: &Store,
    gate: &Gate,
    writer: &mut Writer,
    count: u8,
    m: &mut Meter,
) -> Result<()> {
    let selector = store.check_writer(gate, writer, m)?;
    let next = selector
        .reserved
        .checked_sub(count)
        .ok_or("reserve underflow")?;
    let mut after = selector.clone();
    after.epoch = selector.epoch.checked_add(1).ok_or("epoch wrap")?;
    after.prev = writer.digest;
    after.reserved = next;
    after.check()?;
    let digest = write_selector_atomic(&store.dir, &after, m)?;
    gate.selected(digest);
    writer.digest = digest;
    writer.epoch = after.epoch;
    Ok(())
}
