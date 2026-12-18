use super::*;
use data::{Counters, Device, Pass};

pub(super) fn device(d: &Device) -> Result<()> {
    let mut ids = BTreeSet::new();
    require(
        (1..=32).contains(&d.layers.len())
            && d.layers.iter().all(|l| {
                ids.insert((l.major, l.minor))
                    && l.major != 0
                    && l.logical == 512
                    && l.physical >= 512
                    && l.physical.is_power_of_two()
                    && l.minimum > 0
                    && l.minimum.is_multiple_of(512)
            }),
        "sector device: invalid or repeated layer",
    )
}

pub(super) fn compare(a: &Counters, b: &Counters, n: usize, bytes: u64, reads: u64) -> Result<()> {
    require(
        a.layers.len() == n
            && b.layers.len() == n
            && a.task_bytes.is_multiple_of(512)
            && b.task_bytes.is_multiple_of(512)
            && b.task_bytes
                .checked_sub(a.task_bytes)
                .is_some_and(|x| x >= bytes)
            && b.task_syscr
                .checked_sub(a.task_syscr)
                .is_some_and(|x| x >= reads),
        "sector counter: short task or missing layer",
    )?;
    for (old, new) in a.layers.iter().zip(&b.layers) {
        require(
            new.requests >= old.requests
                && (reads == 0 || new.requests > old.requests)
                && new
                    .sectors
                    .checked_sub(old.sectors)
                    .and_then(|v| v.checked_mul(512))
                    .is_some_and(|x| x >= bytes),
            "sector counter: block layer reset or short transfer",
        )?;
    }
    Ok(())
}

pub(super) fn check<'a>(
    s: &'a Pass,
    n: usize,
    previous: &mut Option<&'a Counters>,
) -> Result<Value> {
    if let Some(prev) = previous {
        compare(prev, &s.before, n, 0, 0)?;
    }
    let calls = s.bill.data.iter().sum::<u64>() + s.bill.routes;
    let requested = calls * s.width as u64;
    compare(&s.before, &s.after, n, requested, calls)?;
    compare(
        &s.after,
        &s.finished,
        n,
        s.bill.scrub_bytes,
        s.bill.scrub_reads,
    )?;
    *previous = Some(&s.finished);
    let layers = s
        .after
        .layers
        .iter()
        .zip(&s.before.layers)
        .map(|(b, a)| {
            json!({
                "requests":b.requests-a.requests,"bytes":512*(b.sectors-a.sectors)
            })
        })
        .collect::<Vec<_>>();
    Ok(
        json!({"probe":s.probe,"width":s.width,"reads":calls,"requested_bytes":requested,
        "task_bytes":s.after.task_bytes-s.before.task_bytes,"layers":layers,
        "read_ns":s.read_ns,"requests":s.requests,"hits":s.hits,"bill":s.bill,
        "scrub_task_bytes":s.finished.task_bytes-s.after.task_bytes,"scrub_ns":s.scrub_ns}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn concurrent_traffic_is_not_a_reason_to_accept_short_or_reset_counts() {
        let a = Counters {
            task_bytes: 512,
            task_syscr: 10,
            layers: vec![data::Count {
                requests: 20,
                sectors: 32,
            }],
        };
        let mut b = Counters {
            task_bytes: 1536,
            task_syscr: 15,
            layers: vec![data::Count {
                requests: 99,
                sectors: 128,
            }],
        };
        assert!(compare(&a, &b, 1, 1024, 2).is_ok());
        assert!(compare(&a, &b, 1, 1536, 2).is_err());
        assert!(compare(&b, &a, 1, 0, 0).is_err());
        b.layers[0].sectors = 33;
        assert!(compare(&a, &b, 1, 1024, 2).is_err());
        b.layers[0].sectors = u64::MAX;
        assert!(compare(&a, &b, 1, 1024, 2).is_err());
    }
}
