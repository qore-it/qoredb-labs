//! Recompute shard requests and renewal matrices from original objects.
use super::*;

pub(super) fn build(arm: &Arm<'_>, b: &Value) -> Result<()> {
    let l = &arm.layout;
    let p = &arm.plan;
    let s = arm.run.subject;
    let n = arm.groups;
    let inv = &s.inventory;
    let coded = p.group_bytes * n as u64;
    let marker = arm.tier.join("domain.json").metadata()?.len();
    ensure(
        l["schema"] == "qoredb/domain-trial/v1"
            && l["store_id"] == json!(s.id)
            && l["groups"] == n
            && l["ranges"] == inv.ranges
            && l["through"] == inv.transactions
            && l["files"] == p.files.len()
            && l["extents"] == s.counts.len()
            && l["source_bytes"] == inv.object_bytes
            && l["record_bytes"] == 408 * inv.ranges
            && l["group_bytes"] == p.group_bytes
            && l["coded_bytes"] == coded
            && l["fingerprint"] == json!(seal::expected(s, p)?),
        "build layout differs from derived media",
    )?;
    let mut units = vec![0u64; s.counts.len()];
    for (path, bytes) in &p.files {
        units[p.file_units[path]] += bytes.len() as u64;
    }
    ensure(
        b["written_bytes"] == coded
            && b["readback_bytes"] == coded
            && b["seal_bytes"] == marker
            && b["links"] == json!(p.links)
            && b["max_unit_bytes"] == *units.iter().max().expect("nonempty units")
            && (1..=32 * 1024 * 1024).contains(&arm.map_bytes),
        "domain build costs changed",
    )?;
    if n == 4 {
        let base = &s.report["comparison"]["extents"]["grouped"];
        ensure(
            base["coded_bytes"] == coded
                && base["files"] == p.files.len()
                && base["shard_bytes_per_pass"] == p.point_bytes
                && base["proof_bytes_per_pass"] == 408 * inv.transactions,
            "experimental 4/2 costs differ from the physical control",
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debit_only_the_first_k_available_roles_including_out_of_order_masks() {
        let mut expected = Reads::default();
        expected.add(&[7, 9, 11, 1, 3, 5], (1 << 3) | (1 << 5), 1024);
        assert_eq!(
            expected.bytes,
            [0, 1024, 0, 1024, 0, 1024, 0, 0, 0, 1024, 0, 0]
        );
        let mut receipt = json!({"reads":4,"checks":1,"missing":2,"rejected":0,"bad_length":0,
            "slot_bytes":expected.bytes,"read_bytes":4096});
        expected.verify(&receipt).unwrap();
        receipt["slot_bytes"][1] = json!(0);
        receipt["slot_bytes"][7] = json!(1024);
        assert!(expected.verify(&receipt).is_err());
        assert!(expected.verify(&Value::Null).is_err());
    }
}

#[derive(Default)]
struct Reads {
    checks: u64,
    missing: u64,
    reads: u64,
    bytes: [u64; 12],
}

impl Reads {
    fn add(&mut self, roles: &[usize], mask: u8, bytes: u64) {
        let mut need = roles.len() - 2;
        for &s in roles {
            if mask & (1 << (s / 2)) != 0 {
                self.missing += 1;
                continue;
            }
            self.reads += 1;
            self.bytes[s] += bytes;
            need -= 1;
            if need == 0 {
                break;
            }
        }
        self.checks += 1;
    }

    fn verify(&self, io: &Value) -> Result<()> {
        let want = json!({"reads":self.reads,"checks":self.checks,"missing":self.missing,
            "rejected":0,"bad_length":0,"slot_bytes":self.bytes,"read_bytes":self.bytes.iter().sum::<u64>()});
        ensure(
            io == &want,
            &format!("unexpected role read charges: {io} != {want}"),
        )
    }
}

pub(super) fn cold(arm: &Arm<'_>, out: &Value, mask: u8) -> Result<()> {
    boundaries(arm, out, mask, mask)
}

pub(super) fn boundaries(arm: &Arm<'_>, out: &Value, first: u8, last: u8) -> Result<()> {
    let inv = &arm.run.subject.inventory;
    let k = arm.groups as u64 - 2;
    let mut expected = Reads::default();
    for (i, mask) in [(0, first), (inv.objects.len() - 1, last)] {
        let len = inv.sizes[6 * i].1;
        expected.add(&arm.plan.roles[i], mask, len.div_ceil(k));
    }
    expected.verify(&out["cold"])
}

pub(super) fn slots(arm: &Arm<'_>, io: &Value, mask: u8) -> Result<()> {
    point_reads(arm, mask).verify(io)
}

pub(super) fn point_slots(arm: &Arm<'_>, mask: u8) -> [u64; 12] {
    point_reads(arm, mask).bytes
}

fn point_reads(arm: &Arm<'_>, mask: u8) -> Reads {
    let inv = &arm.run.subject.inventory;
    let k = arm.groups as u64 - 2;
    let mut expected = Reads::default();
    for (i, frame) in inv.frames.iter().enumerate() {
        for task in [Some(i), frame.anchor.map(|a| a as usize - 1)]
            .into_iter()
            .flatten()
        {
            let base = task / 6;
            let offset: u64 = inv.sizes[6 * base..task].iter().map(|p| p.0).sum();
            let bytes = (offset + inv.sizes[task].0).div_ceil(k) - offset / k;
            expected.add(&arm.plan.roles[base], mask, bytes);
        }
    }
    expected
}

#[derive(Clone, Copy)]
pub(super) enum Target {
    Empty,
    Partial(usize),
    Damaged(u64),
    Intact,
}

pub(super) fn bill(
    arm: &Arm<'_>,
    v: &Value,
    target: usize,
    held: Option<usize>,
    units: std::ops::Range<usize>,
    state: Target,
) -> Result<()> {
    let expected = expected_bill(arm, number(v, "elapsed_us")?, target, held, units, state)?;
    ensure(
        &expected == v,
        &format!("repair page or physical charges differ: {v} != {expected}"),
    )
}

pub(super) fn expected_bill(
    arm: &Arm<'_>,
    elapsed: u64,
    target: usize,
    held: Option<usize>,
    units: std::ops::Range<usize>,
    state: Target,
) -> Result<Value> {
    let subject = arm.run.subject;
    let mut links = [[0u64; 12]; 12];
    let k = arm.groups - 2;
    let mut h = 0;
    let mut at = 0;
    let mut max = 0;
    let mut old = 0;
    let mut created = 0;
    let mut files = 0;
    let mut start = 0;
    let mut end = 0;
    for (index, &count) in subject.counts.iter().enumerate() {
        if units.contains(&index) {
            if index == units.start {
                start = at;
            }
            end = at + count;
            let mut bytes = 0;
            let present = match state {
                Target::Empty => false,
                Target::Partial(c) => index < c,
                _ => true,
            };
            let mut destinations = [false; 2];
            for r in at..end {
                let size = subject.inventory.sizes[6 * r].1.div_ceil(k as u64);
                let slots = &arm.plan.roles[r];
                let dst = *slots
                    .iter()
                    .find(|s| **s / 2 == target)
                    .ok_or_else(|| invalid("no target symbol"))?;
                destinations[dst % 2] = true;
                let needed = k - usize::from(held.is_none());
                for &slot in slots
                    .iter()
                    .filter(|s| **s / 2 != target && Some(**s / 2) != held)
                    .take(needed)
                {
                    links[slot][dst] += size;
                }
                bytes += size;
            }
            let filled = destinations.iter().filter(|v| **v).count() as u64;
            if present {
                old += bytes;
            } else {
                created += filled;
            }
            files += filled;
            max = max.max(bytes);
            h += bytes;
        }
        at += count;
    }
    ensure(
        start < end && units.end <= subject.counts.len(),
        "empty or unbounded repair page",
    )?;
    let rewritten = if let Target::Damaged(bytes) = state {
        bytes
    } else {
        0
    };
    let next = (end < at).then_some(6 * end);
    let mut expected = json!({"target":target,"withheld":held,"after":6*start,"through":6*end,"next":next,
        "extents":units.len(),"ranges":end-start,"record_bytes":408*(end-start),
        "donor_bytes":h*(k-usize::from(held.is_none())) as u64,"target_read_bytes":old,
        "written_bytes":h-old+rewritten,"readback_bytes":h-old+rewritten,"created":created,
        "repaired":u64::from(rewritten>0),"checked_files":files,"links":links,
        "max_unit_bytes":max});
    expected["elapsed_us"] = json!(elapsed);
    Ok(expected)
}

pub(super) fn mixed_intervals(
    arm: &Arm<'_>,
    out: &Value,
    target: usize,
    held: usize,
    active: bool,
) -> Result<()> {
    let s = arm.run.subject;
    let r = &out["mixed"];
    answers::verify(s, &arm.plan, &out["probe"], true)?;
    let excluded = (1 << held) | if active { 0 } else { 1 << target };
    slots(arm, &out["probe"]["point_io"], excluded)?;
    let start = number(r, "start_us")?;
    let done = number(r, "end_us")?;
    let elapsed = number(r, "elapsed_us")?;
    ensure(
        start <= done
            && done <= elapsed
            && elapsed <= number(out, "elapsed_us")?
            && number(out, "restart_us")? <= number(out, "elapsed_us")?
            && r["through"] == s.inventory.transactions + 22
            && r["point_sha256"] == s.expected.concurrent,
        "mixed cut, points or recovery timing changed",
    )?;
    for (kind, field) in [("commits", "overlap_commits"), ("reads", "overlap_reads")] {
        let pairs: Vec<[u64; 2]> = serde_json::from_value(r[kind].clone())?;
        let overlap = pairs
            .iter()
            .filter(|&&[a, b]| active && a < done && b > start)
            .count();
        ensure(
            pairs.len() == 16
                && pairs.iter().all(|&[a, b]| a <= b && b <= elapsed)
                && pairs.windows(2).all(|w| w[0][1] <= w[1][0])
                && r[field] == overlap,
            "offered work or overlap disagrees with intervals",
        )?;
    }
    let commits: Vec<[u64; 2]> = serde_json::from_value(r["commits"].clone())?;
    let reads: Vec<[u64; 2]> = serde_json::from_value(r["reads"].clone())?;
    ensure(
        commits.iter().zip(&reads).all(|(c, p)| c[1] <= p[0])
            && reads
                .iter()
                .zip(commits.iter().skip(1))
                .all(|(p, c)| p[1] <= c[0]),
        "mixed reads and durable acknowledgements out of order",
    )?;
    if active {
        ensure(
            number(&r["repair"], "elapsed_us")? <= (done - start).saturating_add(1),
            "repair outlasted worker interval",
        )?;
    } else {
        ensure(r["repair"].is_null(), "parked control ran repair")?;
    }
    Ok(())
}

pub(super) fn mixed(
    arm: &Arm<'_>,
    out: &Value,
    target: usize,
    held: usize,
    active: bool,
) -> Result<()> {
    mixed_intervals(arm, out, target, held, active)?;
    if active {
        bill(
            arm,
            &out["mixed"]["repair"],
            target,
            Some(held),
            0..arm.plan.counts.len(),
            Target::Empty,
        )?;
    }
    Ok(())
}
