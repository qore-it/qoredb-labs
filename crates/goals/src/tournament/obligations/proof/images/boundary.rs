use super::*;

pub(super) fn check(expected: Identity, first: Image, second: Image) -> Result<u64> {
    let mut count = 0u64;
    ensure(
        install(expected, Some(first), None).is_err(),
        "missing owner image accepted",
    )?;
    count += 1;
    ensure(
        install(expected, None, Some(second)).is_err(),
        "missing owner image accepted",
    )?;
    count += 1;
    ensure(
        install(expected, Some(first), Some(first)).is_err(),
        "duplicate owner image accepted",
    )?;
    count += 1;
    ensure(
        install(expected, Some(second), Some(second)).is_err(),
        "duplicate owner image accepted",
    )?;
    count += 1;
    let mut fields = expected;
    fields.fields = true;
    ensure(
        install(fields, Some(first), Some(second)).is_err(),
        "materialized images accepted as field delivery",
    )?;
    count += 1;
    let mut a = first;
    a.digest ^= 1;
    ensure(
        install(expected, Some(a), Some(second)).is_err(),
        "digest tamper accepted",
    )?;
    count += 1;
    Ok(count)
}

pub(super) fn mutations(
    task: Task,
    split: usize,
    order: Four,
    truth: Applied,
    expected: Identity,
    first: Image,
    second: Image,
) -> Result<(u64, u64)> {
    let mut count = 0u64;
    let mut verdict_only = 0u64;
    let reject = |candidate: Option<Image>, other: Option<Image>, msg: &str| -> Result<()> {
        ensure(install(expected, candidate, other).is_err(), msg)?;
        Ok(())
    };
    let mut a = first;
    a.owner = 2;
    a = a.sealed();
    reject(Some(a), Some(second), "altered owner accepted")?;
    count += 1;

    let mut a = first;
    a.split = if split == 0 { 1 } else { 0 };
    a = a.sealed();
    reject(Some(a), Some(second), "altered split accepted")?;
    count += 1;

    let mut a = first;
    a.task = FRESH[(FRESH.iter().position(|t| *t == task).unwrap_or(0) + 1) % FRESH.len()];
    a = a.sealed();
    reject(Some(a), Some(second), "altered task accepted")?;
    count += 1;

    let mut a = first;
    a.parent += 1;
    a = a.sealed();
    reject(Some(a), Some(second), "altered parent accepted")?;
    count += 1;

    let mut a = first;
    a.epoch += 1;
    a = a.sealed();
    reject(Some(a), Some(second), "altered epoch accepted")?;
    count += 1;

    let mut a = first;
    a.cut[0] = if a.cut[0] == 2 { 0 } else { a.cut[0] + 1 };
    a = a.sealed();
    reject(Some(a), Some(second), "altered cut accepted")?;
    count += 1;

    let mut a = first;
    a.order = [order[1], order[0], order[2], order[3]];
    a = a.sealed();
    reject(Some(a), Some(second), "altered order accepted")?;
    count += 1;

    let mut a = first;
    a.decisions[0] = (a.decisions[0] + 1) % 4;
    a = a.sealed();
    reject(Some(a), Some(second), "altered decisions accepted")?;
    count += 1;

    let mut a = first;
    a.fields = true;
    a = a.sealed();
    reject(Some(a), Some(second), "altered fields flag accepted")?;
    count += 1;

    for img in [first, second] {
        let mut a = img;
        let key = (0..4u8).find(|&key| owned(split, img.owner, key)).unwrap() as usize;
        a.root[key] = if truth.root[key] == 0 { 1 } else { 0 };
        a = a.sealed();
        let other = if img.owner == 0 { second } else { first };
        reject(Some(a), Some(other), "verdict-only root altered accepted")?;
        count += 1;
        verdict_only += 1;
        if let Some(i) = img.feed.iter().position(|entry| entry.is_some()) {
            let mut a = img;
            a.feed[i] = None;
            a = a.sealed();
            reject(Some(a), Some(other), "verdict-only feed altered accepted")?;
            count += 1;
            verdict_only += 1;
        }
    }
    ensure(verdict_only > 0, "no verdict-only image mutation exercised")?;
    Ok((count, verdict_only))
}
