use super::*;

#[derive(Debug, Serialize)]
pub(super) struct Clock {
    pub gbps: u64,
    pub recorded: Limit,
    pub submitted: Limit,
    pub min_prefix: Option<u8>,
    pub schedules_at_probe: usize,
    pub by_saved_rounds: Vec<Limit>,
}

#[derive(Debug, Clone, Serialize)]
pub(super) struct Limit {
    pub max_ns: Option<u64>,
    pub binding: String,
    pub next_ns: u64,
    pub next_used_ns: u64,
    pub budget_ns: u64,
    pub two_force_ns: Option<u64>,
    pub probe: bool,
}

#[derive(Deserialize)]
struct Work {
    label: String,
    budget_ns: u64,
    fixed_ns: u64,
    count: u64,
    caller_ns: u64,
    saved_ns: u64,
}

fn price(work: &[Work], savings: u64, probe: u64) -> Result<Limit> {
    check(work.len() == 14 && savings <= 6, "wrong clock shape")?;
    let mut rows = vec![];
    for (i, w) in work.iter().enumerate() {
        let dependent = matches!(w.label.as_str(), "Reply:1" | "Reply:2");
        check(
            w.count > 0
                && dependent == matches!(i, 7 | 8)
                && w.saved_ns == if dependent { 24000 } else { 0 }
                && w.caller_ns == if dependent { 16000 } else { 0 },
            "unearned read overlap",
        )?;
        let saved = if dependent { 4000 * savings } else { 0 };
        let fixed = w
            .fixed_ns
            .checked_sub(saved)
            .ok_or_else(|| invalid("unfunded reads"))?;
        rows.push((w, fixed));
    }
    let fits = |ns: u64| rows.iter().all(|(w, f)| *f + w.count * ns <= w.budget_ns);
    // Find the first unfunded integer, including a failure at zero.
    let (mut lo, mut hi) = (0, 120833);
    while lo < hi {
        let mid = (lo + hi) / 2;
        if fits(mid) {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    let (w, used) = rows
        .iter()
        .map(|&(w, f)| (w, f + w.count * lo))
        .find(|(w, v)| *v > w.budget_ns)
        .ok_or_else(|| invalid("missing adjacent clock failure"))?;
    let max_ns = lo.checked_sub(1);
    let independent = rows
        .iter()
        .map(|(w, f)| w.budget_ns.checked_sub(*f).map(|x| x / w.count))
        .min()
        .flatten();
    check(
        independent == max_ns && !fits(646641),
        "clock endpoints disagree",
    )?;
    Ok(Limit {
        max_ns,
        binding: w.label.clone(),
        budget_ns: w.budget_ns,
        next_ns: lo,
        next_used_ns: used,
        probe: fits(probe),
        two_force_ns: max_ns.map(|n| n / 2),
    })
}

pub(super) fn clocks(p: &Plan64, prices: &Value) -> Result<(Vec<Clock>, u64)> {
    let scan = prices["clocks"]
        .as_array()
        .and_then(|v| v.iter().find(|l| l["serving"] == "scan"))
        .ok_or_else(|| invalid("no scan control"))?;
    let input = &prices["source"]["windows"];
    for i in [7, 8] {
        let steps = input[i]["steps"]
            .as_array()
            .ok_or_else(|| invalid("no caller trace"))?;
        check(
            steps.len() == 14
                && steps[0]["kind"] == "View"
                && steps[1]["kind"] == "Observe"
                && steps[2..9]
                    .iter()
                    .all(|s| s["kind"] == "View" && s == &steps[2])
                && steps[9]["kind"] == "Offer",
            "invalid post-observation cohort",
        )?;
    }
    let mut clocks = vec![];
    for (k, &gbps) in p.links_gbps.iter().enumerate() {
        let l = &scan["links"][k];
        check(l["gbps"] == gbps, "changed ordering link")?;
        let work: Vec<Work> = serde_json::from_value(l["charges"].clone())?;
        let by_saved_rounds = (0..=6)
            .map(|rounds| price(&work, rounds, p.probe_device_ns))
            .collect::<Result<Vec<_>>>()?;
        let recorded = by_saved_rounds[0].clone();
        let submitted = by_saved_rounds[6].clone();
        for (limit, base) in [(&recorded, &l["recorded"]), (&submitted, &l["coalesced"])] {
            check(
                base["ceiling_ns"] == json!(limit.max_ns)
                    && base["binding"] == limit.binding
                    && base["next_used_ns"] == limit.next_used_ns
                    && base["probe_fits"] == limit.probe,
                "D063 clock changed",
            )?;
        }
        let min_prefix = by_saved_rounds
            .iter()
            .position(|l| l.probe)
            .map(|i| i as u8 + 1);
        // A set bit requires a fresh confirmation between two adjacent views.
        let schedules_at_probe = (0..64u8)
            .filter(|m| by_saved_rounds[6 - m.count_ones() as usize].probe)
            .count();
        clocks.push(Clock {
            gbps,
            recorded,
            submitted,
            min_prefix,
            schedules_at_probe,
            by_saved_rounds,
        });
    }
    Ok((
        clocks,
        scan["ingress_bps"]
            .as_u64()
            .ok_or_else(|| invalid("missing order rate"))?,
    ))
}

#[test]
fn impossible_zero_and_late_callers() {
    let mut rows = (0..14)
        .map(|i| {
            let dependent = matches!(i, 7 | 8);
            Work {
                label: if dependent {
                    format!("Reply:{}", i - 6)
                } else {
                    "other".into()
                },
                budget_ns: 120832,
                fixed_ns: if dependent { 96440 } else { 70000 },
                count: 1,
                caller_ns: if dependent { 16000 } else { 0 },
                saved_ns: if dependent { 24000 } else { 0 },
            }
        })
        .collect::<Vec<_>>();
    assert!(!price(&rows, 1, 32000).unwrap().probe);
    assert!(price(&rows, 2, 32000).unwrap().probe);
    assert_eq!(price(&rows, 0, 32000).unwrap().max_ns, Some(24392));
    assert!(price(&rows, 7, 32000).is_err());
    rows[5].fixed_ns = 120832;
    assert_eq!(price(&rows, 6, 32000).unwrap().max_ns, Some(0));
    rows[5].fixed_ns += 1;
    assert_eq!(price(&rows, 6, 32000).unwrap().max_ns, None);
    rows[0].saved_ns = 4000;
    assert!(price(&rows, 0, 32000).is_err());
}
