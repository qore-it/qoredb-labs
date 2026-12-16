use super::*;
use losses::{erase, move_group};
use verify::Target;

pub(super) fn damage(a: &Arm<'_>) -> Result<Value> {
    let seal = a.tier.join("domain.json");
    let original = fs::read(&seal)?;
    let mut altered = original.clone();
    altered[0] ^= 1;
    fs::write(&seal, altered)?;
    a.exec(&a.db, "probe", &[], Some("tier object checksum mismatch"))?;
    fs::write(&seal, original)?;
    for g in 0..3 {
        move_group(a, g, false)?;
    }
    a.exec(
        &a.db,
        "probe",
        &[],
        Some("more than two domains unavailable"),
    )?;
    for g in 0..3 {
        move_group(a, g, true)?;
    }
    a.exec(
        &a.db,
        "repair",
        &["0".into(), "1".into(), "1".into(), "1".into()],
        Some("expected a domain extent boundary"),
    )?;
    let slot = a.plan.roles[0][0];
    let target = slot / 2;
    let held = (target + 1) % a.groups;
    let second = (target + 2) % a.groups;
    let relative = PathBuf::from(format!("slot-{slot}"));
    let (name, bytes) = a
        .plan
        .files
        .iter()
        .find(|(f, _)| f.parent() == Some(&relative) && a.plan.file_units[*f] == 0)
        .ok_or_else(|| invalid("missing first systematic piece"))?;
    let file = a.tier.join(name);
    let mut changed = bytes.clone();
    changed[0] ^= 1;
    fs::write(&file, &changed)?;
    ensure(
        a.plan.verify(&a.tier).is_err(),
        "media oracle accepted one bad byte",
    )?;
    move_group(a, held, false)?;
    let fallback = a.call("probe", &[], 1 << held)?;
    let p = &fallback["probe"];
    ensure(
        p["point_sha256"] == a.run.subject.expected.points
            && p["feed_sha256"] == a.run.subject.expected.original
            && number(&p["point_io"], "rejected")? > 0
            && number(&p["point_io"], "reads")? > a.plan.point_reads,
        "intact alternative basis did not preserve the history",
    )?;
    move_group(a, second, false)?;
    a.exec(
        &a.db,
        "probe",
        &[],
        Some("no authenticated surviving domain basis"),
    )?;
    move_group(a, second, true)?;
    ensure(
        fs::read(&file)? == changed,
        "failed read mutated a damaged file",
    )?;
    let heal = a.call("repair", &[target, held, 0, 4096], 1 << held)?;
    verify::bill(
        a,
        &heal["repair"],
        target,
        Some(held),
        0..a.run.subject.counts.len(),
        Target::Damaged(bytes.len() as u64),
    )?;
    move_group(a, held, true)?;
    a.complete()?;
    Ok(
        json!({"changed_slot":slot,"file_bytes":bytes.len(),"fallback":fallback,"heal":heal,
        "tampered_seal_refused":true,"three_lost_refused":true,"split_refused":true,"exhausted_refused":true}),
    )
}

pub(super) fn restart(a: &Arm<'_>) -> Result<Value> {
    let t = a.groups - 1;
    let h = 0;
    move_group(a, h, false)?;
    erase(a, t)?;
    let first = a.call("repair", &[t, h, 0, 1], 1 << h)?;
    let units = a.run.subject.counts.len();
    verify::bill(a, &first["repair"], t, Some(h), 0..1, Target::Empty)?;
    let mut resumed = Value::Null;
    if units > 1 {
        let after = number(&first["repair"], "through")? as usize;
        resumed = a.call("repair", &[t, h, after, 4096], 1 << h)?;
        verify::bill(a, &resumed["repair"], t, Some(h), 1..units, Target::Empty)?;
        move_group(a, h, true)?;
        a.complete()?;
        move_group(a, h, false)?;
        erase(a, t)?;
        let rerun = a.call("repair", &[t, h, 0, 1], 1 << h)?;
        verify::bill(a, &rerun["repair"], t, Some(h), 0..1, Target::Empty)?;
    }
    let restart = a.call("repair", &[t, h, 0, 4096], 1 << h)?;
    verify::bill(
        a,
        &restart["repair"],
        t,
        Some(h),
        0..units,
        Target::Partial(1),
    )?;
    move_group(a, h, true)?;
    a.complete()?;
    let charge = |p: &Value| -> Result<u64> {
        [
            "target_read_bytes",
            "donor_bytes",
            "written_bytes",
            "readback_bytes",
            "record_bytes",
        ]
        .iter()
        .try_fold(0u64, |v, key| {
            v.checked_add(number(p, key)?)
                .ok_or_else(|| invalid("repair charge overflow"))
        })
    };
    let normal = a.plan.group_bytes * a.groups as u64 + number(&a.layout, "record_bytes")?;
    let spent = charge(&first["repair"])?
        .checked_add(charge(&restart["repair"])?)
        .ok_or_else(|| invalid("recovery charge overflow"))?;
    let extra = spent
        .checked_sub(normal)
        .ok_or_else(|| invalid("negative recovery work"))?;
    Ok(json!({"first":first,"resumed":resumed,"from_zero":restart,
        "extra_bytes":extra,"complete_first_page":units==1}))
}
