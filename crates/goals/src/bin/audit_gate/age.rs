use super::types::{Cell, Limits};

pub fn check(
    cell: &Cell,
    debt: Option<u64>,
    limits: &Limits,
    reasons: &mut Vec<String>,
    deficits: &mut Vec<String>,
) {
    let Some(age) = cell.audit.debt_age else {
        if limits.max_sampled_debt_age_ms.is_some() {
            reasons.push("audit.debt_age is required for the sampled age bound".into());
        }
        return;
    };

    let required_samples = u128::from(cell.completed_ops) + 2;
    if u128::from(age.samples) < required_samples {
        reasons.push(format!(
            "audit debt age has {} samples; the initial, operation and final snapshots require at least {required_samples}",
            age.samples
        ));
    }
    if age.window_end_ns == 0
        || age.max_sample_gap_ns == 0
        || age.max_sample_gap_ns > age.window_end_ns
        || age.peak_sampled_oldest_ns > age.window_end_ns
        || cell.p99_ns.0.is_some_and(|p99| p99 > age.window_end_ns)
    {
        reasons.push("audit debt age, sample gap or p99 lies outside the measured window".into());
    }

    if let Some(debt) = debt {
        let expected_oldest = (debt > 0).then(|| cell.audit.audited_through + 1);
        let end_age = age.oldest_unverified_age_ns.0;
        if age.oldest_unverified_sequence.0 != expected_oldest
            || end_age.is_some() != expected_oldest.is_some()
        {
            deficits
                .push("window-end oldest unverified sequence or age disagrees with debt".into());
        }
        if end_age.is_some_and(|end_age| end_age > age.peak_sampled_oldest_ns) {
            deficits.push("window-end debt age exceeds the declared sampled peak".into());
        }
    }

    if let Some(max_ms) = limits.max_sampled_debt_age_ms
        && u128::from(age.peak_sampled_oldest_ns) > u128::from(max_ms) * 1_000_000
    {
        deficits.push(format!(
            "sampled oldest audit debt age {} ns exceeds operator bound {max_ms} ms",
            age.peak_sampled_oldest_ns
        ));
    }
}
