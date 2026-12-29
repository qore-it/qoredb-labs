use super::*;
use crate::bench_maintenance::backfill::{load::Ack, metrics::Sample, reads::Read};

// Status is observed under the same writer guard as installation. Once a
// batch meets the locked head, later writes advance the index synchronously
// without incrementing background counters.
pub(super) fn watermarks(events: &[Event], samples: &[Sample]) -> Result<()> {
    let mut installed = 0;
    let mut rows = 0;
    let mut bytes = 0;
    let mut prepared = 0;
    for s in samples {
        let m = &s.raw;
        let batches = number_in(m, "text_batches")?;
        ensure(
            (installed as u64..=events.len() as u64).contains(&batches),
            "unexpected background cursor",
        )?;
        while installed < batches as usize {
            let e = &events[installed];
            ensure(
                e.locked_head <= s.head,
                "background batch beyond observed head",
            )?;
            rows += e.installed_rows;
            bytes += e.installed_bytes;
            prepared += e.prepare_ns / 1000;
            installed += 1;
        }
        let expected = if let Some(next) = events.get(installed) {
            ensure(
                next.locked_head >= s.head && s.through < s.head,
                "background work after handoff",
            )?;
            PREFIX_INDEX + rows
        } else {
            s.head
        };
        ensure(
            s.through == expected
                && m["text_transactions"] == rows
                && m["decoded_bytes"] == bytes
                && m["prepare_us"] == prepared,
            "observed prefix differs from measured background work",
        )?;
    }
    ensure(installed == events.len(), "unobserved handoff batch")
}

pub(in crate::bench_maintenance::backfill) fn pins(
    acks: &[Ack],
    reads: &[Read],
    samples: &[Sample],
) -> Result<()> {
    let mut finished = acks
        .iter()
        .map(|a| (a.done, a.sequence))
        .collect::<Vec<_>>();
    let mut issued = acks.iter().map(|a| a.issue).collect::<Vec<_>>();
    finished.sort_unstable();
    issued.sort_unstable();
    let mut seen = 0;
    let mut head = SEED;
    let mut through = PREFIX_INDEX;
    for p in reads {
        while seen < finished.len() && finished[seen].0 < p.issue {
            head = head.max(finished[seen].1);
            seen += 1;
        }
        let ceiling = SEED + issued.partition_point(|&t| t <= p.done) as u64;
        if p.cut != PREFIX_INDEX {
            ensure(
                (head..=ceiling).contains(&p.cut),
                "stale or impossible current pin",
            )?;
            head = p.cut;
        }
        let before = number_in_coverage(p)?;
        let prior = samples.partition_point(|s| s.t < p.issue);
        if prior != 0 {
            through = through.max(samples[prior - 1].through);
        }
        ensure(
            (through..=ceiling).contains(&before),
            "inconsistent rank coverage clock",
        )?;
        through = if p.path == "index" {
            before.max(p.cut)
        } else {
            before
        };
        // One observation can straddle the query. The next is definitely later.
        let after = samples.partition_point(|s| s.t <= p.done);
        if let Some(later) = samples.get(after + 1) {
            ensure(
                later.through >= through && later.head >= head,
                "rank ahead of later coverage",
            )?;
        }
    }
    Ok(())
}

fn number_in_coverage(p: &Read) -> Result<u64> {
    p.coverage_before
        .ok_or_else(|| GoalError::Invalid("missing pre-search watermark".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn observation(head: u64, through: u64, n: u64) -> Sample {
        Sample {
            t: 0,
            head,
            through,
            due: 0,
            in_flight: 0,
            debt: head - through,
            combined: head - through,
            rss: 0,
            high_water: 0,
            raw: json!({"text_batches":n,"text_transactions":n,
                "decoded_bytes":1000*n,"prepare_us":2*n}),
        }
    }
    #[test]
    fn publication_after_the_last_batch_is_not_more_background_work() {
        let e = Event {
            previous: 16,
            snapshot: 17,
            locked_head: 17,
            original_rows: 1,
            original_bytes: 1000,
            refreshed: false,
            installed_rows: 1,
            installed_bytes: 1000,
            prepare_ns: 2000,
            wait_ns: 1,
            select_ns: 1,
            install_ns: 3,
            hold_ns: 5,
        };
        let events = &[e];
        let mut s = [
            observation(17, 16, 0),
            observation(17, 17, 1),
            observation(32, 32, 1),
        ];
        watermarks(events, &s).unwrap();
        s[1] = observation(17, 17, 0);
        assert!(watermarks(events, &s).is_err());
        s[1] = observation(17, 17, 1);
        s[2].raw["decoded_bytes"] = json!(2000);
        assert!(watermarks(events, &s).is_err());
        assert!(watermarks(events, &s[..1]).is_err());
    }
    #[test]
    fn a_stale_cut_cannot_replace_a_live_read() {
        let ack = Ack {
            slot: SEED,
            sequence: SEED + 1,
            due: 0,
            issue: 1,
            done: 2,
        };
        let mut p = Read {
            due: 0,
            issue: 3,
            done: 4,
            cut: SEED + 1,
            path: "index".into(),
            coverage_before: Some(SEED + 1),
        };
        pins(&[ack], std::slice::from_ref(&p), &[]).unwrap();
        p.cut = SEED;
        assert!(pins(&[ack], std::slice::from_ref(&p), &[]).is_err());
        p.cut = SEED + 2;
        assert!(pins(&[ack], &[p], &[]).is_err());
    }
}
