use super::{Result, SyncCall, TRACE_SLOP_NS, WriteSpan};

pub fn assign<'a>(
    writes: &[WriteSpan],
    calls: &[&'a SyncCall],
    low: &mut u64,
    high: &mut u64,
) -> Result<Vec<Vec<&'a SyncCall>>> {
    for (index, call) in calls.iter().enumerate() {
        let mut options = candidates(writes, call, *low, *high);
        let (_, a, b) = options
            .next()
            .ok_or_else(|| format!("sync {} fits no foreground write span", index + 1))?;
        if options.next().is_none() {
            *low = a;
            *high = b;
        }
    }

    let mut groups = vec![Vec::new(); writes.len()];
    for (index, &call) in calls.iter().enumerate() {
        let mut options = candidates(writes, call, *low, *high);
        let (owner, a, b) = options
            .next()
            .ok_or_else(|| format!("sync {} fits no globally aligned write", index + 1))?;
        if options.next().is_some() {
            return Err(format!(
                "sync {} has more than one possible write owner",
                index + 1
            ));
        }
        *low = a;
        *high = b;
        groups[owner].push(call);
    }
    Ok(groups)
}

fn candidates(
    writes: &[WriteSpan],
    call: &SyncCall,
    low: u64,
    high: u64,
) -> impl Iterator<Item = (usize, u64, u64)> {
    let first = writes.partition_point(|write| {
        write
            .end_ns
            .saturating_add(high)
            .saturating_add(TRACE_SLOP_NS)
            < call.end_ns
    });
    let stop = writes.partition_point(|write| {
        write.start_ns.saturating_add(low) <= call.start_ns.saturating_add(TRACE_SLOP_NS)
    });
    (first..stop).filter_map(move |index| {
        let write = &writes[index];
        let a = low.max(
            call.end_ns
                .saturating_sub(write.end_ns.saturating_add(TRACE_SLOP_NS)),
        );
        let b = high.min(
            call.start_ns
                .saturating_add(TRACE_SLOP_NS)
                .saturating_sub(write.start_ns),
        );
        (a <= b).then_some((index, a, b))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::write_evidence::correlate::{Window, join};

    #[test]
    fn keeps_the_third_sync_and_bounds_durable_overlap() {
        let window = Window {
            start_unix_ns: 200_000_000,
            end_unix_ns: 600_000_000,
            duration_ns: 400_000_000,
        };
        let writes = [WriteSpan {
            cycle: 0,
            sequence: 11,
            start_ns: 50_000_000,
            end_ns: 300_000_000,
            durable_ns: 200_000_000,
        }];
        let calls = [
            SyncCall {
                start_ns: 254_000_000,
                end_ns: 280_000_000,
                success: true,
            },
            SyncCall {
                start_ns: 281_000_000,
                end_ns: 420_000_000,
                success: true,
            },
            SyncCall {
                start_ns: 425_000_000,
                end_ns: 480_000_000,
                success: true,
            },
        ];
        assert!(join(window, &writes, &calls, &[], false).is_err());
        let mapped = join(window, &writes, &calls, &[], true).unwrap();
        assert_eq!(mapped.authority_syncs_in_window, 3);
        assert_eq!(mapped.sync_total_ns, 220_000_000);
        assert_eq!(mapped.writes_with_extra_syncs.unwrap()[0].calls, 3);
        assert_eq!(
            mapped.stalls[0].durable_sync_wall_lower_ns,
            Some(169_900_000)
        );
        assert_eq!(
            mapped.stalls[0].durable_sync_wall_upper_ns,
            Some(200_000_000)
        );
    }

    #[test]
    fn rejects_a_sync_that_could_belong_to_either_write() {
        let spans = [
            WriteSpan {
                cycle: 0,
                sequence: 1,
                start_ns: 0,
                end_ns: 100_000,
                durable_ns: 70_000,
            },
            WriteSpan {
                cycle: 1,
                sequence: 2,
                start_ns: 100_000,
                end_ns: 200_000,
                durable_ns: 70_000,
            },
        ];
        let call = SyncCall {
            start_ns: 1_100_000,
            end_ns: 1_100_006,
            success: true,
        };
        let error = assign(&spans, &[&call], &mut 970_000, &mut 1_030_000)
            .err()
            .unwrap();
        assert!(error.contains("more than one possible write owner"));
    }
}
