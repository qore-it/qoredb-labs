use super::*;
use verify::Target;

pub(super) struct Observed {
    pub degraded: Vec<Value>,
    pub ordered: Vec<Value>,
    pub mixed: Vec<Value>,
    pub worst_open_us: u64,
    pub worst_us: u64,
    pub record_bytes: u64,
}

pub(super) fn move_group(a: &Arm<'_>, group: usize, back: bool) -> Result<()> {
    for s in [2 * group, 2 * group + 1] {
        let name = format!("slot-{s}");
        let orig = a.tier.join(&name);
        let away = a.root.join(&name);
        let (from, to) = if back { (away, orig) } else { (orig, away) };
        ensure(
            from.symlink_metadata()?.is_dir() && !to.try_exists()?,
            "unexpected slot binding",
        )?;
        fs::rename(from, to)?;
    }
    Ok(())
}

pub(super) fn erase(a: &Arm<'_>, target: usize) -> Result<()> {
    for i in [2 * target, 2 * target + 1] {
        let relative = PathBuf::from(format!("slot-{i}"));
        let slot = a.tier.join(&relative);
        ensure(
            slot.symlink_metadata()?.is_dir(),
            "replacement mount not present",
        )?;
        for (file, original) in &a.plan.files {
            if file.parent() == Some(&relative) {
                let path = a.tier.join(file);
                ensure(
                    path.symlink_metadata()?.is_file() && fs::read(&path)? == *original,
                    "the previous replacement did not restore its bytes",
                )?;
                fs::remove_file(path)?;
            }
        }
        ensure(
            fs::read_dir(slot)?.next().is_none(),
            "unexpected files in lost group",
        )?;
    }
    Ok(())
}

fn append(a: &Arm<'_>, target: usize, held: usize, active: bool) -> Result<Value> {
    let mode = if active { "on" } else { "off" };
    let db = a.root.join(format!("mixed-{target}-{held}-{mode}"));
    a.run.subject.copy(&db)?;
    let row = a.exec(
        &db,
        "mixed",
        &[target.to_string(), held.to_string(), mode.into()],
        None,
    )?;
    a.bound(&row, 1 << held)?;
    verify::cold(a, &row, (1 << target) | (1 << held))?;
    verify::mixed(a, &row, target, held, active)?;
    Ok(row)
}

fn restore(a: &Arm<'_>, held: usize) -> Result<()> {
    move_group(a, held, true)?;
    a.complete()?;
    Ok(())
}

pub(super) fn exercise(a: &Arm<'_>) -> Result<Observed> {
    let mut stats = Observed {
        degraded: Vec::new(),
        ordered: Vec::new(),
        mixed: Vec::new(),
        worst_open_us: 0,
        worst_us: 0,
        record_bytes: 0,
    };
    let mut pairs: Vec<_> = (0..a.groups)
        .flat_map(|target| {
            (0..a.groups)
                .filter(move |&held| held != target)
                .map(move |held| (target, held))
        })
        .collect();
    if a.run.reverse {
        pairs.reverse();
    }
    let units = 0..a.run.subject.counts.len();
    for &(t, h) in &pairs {
        if t < h {
            move_group(a, t, false)?;
            move_group(a, h, false)?;
            let row = a.probe((1 << t) | (1 << h))?;
            stats.degraded.push(row);
            move_group(a, t, true)?;
            restore(a, h)?;
        }
    }
    for (i, (t, h)) in pairs.into_iter().enumerate() {
        erase(a, t)?;
        move_group(a, h, false)?;
        let page = a.call("repair", &[t, h, 0, 4096], 1 << h)?;
        verify::cold(a, &page, (1 << t) | (1 << h))?;
        let work = &page["repair"];
        verify::bill(a, work, t, Some(h), units.clone(), Target::Empty)?;
        let elapsed = number(work, "elapsed_us")?;
        ensure(
            elapsed > 0 && elapsed <= number(&page, "elapsed_us")?,
            "invalid elapsed repair work",
        )?;
        stats.worst_us = stats.worst_us.max(elapsed);
        stats.record_bytes = number(work, "record_bytes")?;
        stats.worst_open_us = stats.worst_open_us.max(number(&page, "open_us")?);
        restore(a, h)?;
        let returned = a.call("return", &[h], 0)?;
        verify::cold(a, &returned, 0)?;
        verify::bill(
            a,
            &returned["return"],
            h,
            None,
            units.clone(),
            Target::Intact,
        )?;
        stats
            .ordered
            .push(json!({"target":t,"held":h,"page":page,"handback":returned}));

        let active_first = a.run.reverse ^ (i % 2 != 0);
        let mut controls = Value::Null;
        let mut live = Value::Null;
        for active in [active_first, !active_first] {
            move_group(a, h, false)?;
            erase(a, t)?;
            let run = append(a, t, h, active)?;
            if active {
                live = run;
            } else {
                controls = run;
                for s in [2 * t, 2 * t + 1] {
                    ensure(
                        fs::read_dir(a.tier.join(format!("slot-{s}")))?
                            .next()
                            .is_none(),
                        "inactive control changed the missing group",
                    )?;
                }
                let reset = a.call("repair", &[t, h, 0, 4096], 1 << h)?;
                verify::bill(
                    a,
                    &reset["repair"],
                    t,
                    Some(h),
                    units.clone(),
                    Target::Empty,
                )?;
            }
            restore(a, h)?;
        }
        stats.mixed.push(json!({"target":t,"held":h,"active_first":active_first,"active":live,"control":controls}));
    }
    let ordered = a.groups * (a.groups - 1);
    ensure(
        stats.degraded.len() * 2 == ordered
            && stats.mixed.len() == ordered
            && stats.ordered.len() == ordered,
        "missing outage coverage",
    )?;
    Ok(stats)
}
