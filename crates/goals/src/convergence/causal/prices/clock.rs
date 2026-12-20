use super::cold::Cold;
use super::input::{GridPoint, Row};
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Arm {
    Complete,
    Private,
    Rebuild,
    Stream,
}

impl Arm {
    pub(super) const ALL: [Arm; 4] = [Arm::Complete, Arm::Private, Arm::Rebuild, Arm::Stream];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Private => "private",
            Self::Rebuild => "rebuild",
            Self::Stream => "stream",
        }
    }

    pub(super) fn install_stages(self) -> u64 {
        match self {
            Self::Complete | Self::Private => 2,
            Self::Rebuild | Self::Stream => 0,
        }
    }

    pub(super) fn is_control(self) -> bool {
        matches!(self, Self::Complete | Self::Private)
    }

    pub(super) fn retains_extra(self) -> bool {
        matches!(self, Self::Complete | Self::Private)
    }

    pub(super) fn reduces_online(self) -> bool {
        self == Self::Stream
    }
}

pub(super) struct Quote<'a> {
    pub point: &'a GridPoint,
    pub cold: &'a Cold,
    pub arm: Arm,
    pub vote: u64,
    pub cold_fit: bool,
}

pub(super) struct Limit {
    pub max_local_ns: Option<u64>,
    pub next_ns: u64,
    pub binding: String,
    pub cpu_binding: bool,
    pub fits: [bool; 4],
    pub equal_fit: bool,
}

pub(super) fn seals(count: u64, cadence: u64) -> Result<u64> {
    check(count > 0 && cadence > 0, "invalid seal cadence")?;
    Ok(count.div_ceil(cadence))
}

pub(super) fn combined_extra_ns(rate: u64) -> Result<u128> {
    check(rate > 0, "zero byte rate")?;
    Ok(u128::from(COMBINED_EXTRA_BYTES).div_ceil(u128::from(rate)))
}

pub(super) fn rotation_ns(g: u64) -> Result<u128> {
    check(matches!(g, 50 | 100), "unknown D072 link rate")?;
    Ok((u128::from(ROTATION_BYTES) * 8).div_ceil(u128::from(g)))
}

pub(super) fn support_ns(cold: &Cold, rate: u64) -> Result<u128> {
    check(rate > 0, "zero byte rate")?;
    let bytes = u128::from(cold.hot)
        + u128::from(cold.audit)
        + u128::from(cold.repair)
        + 2 * u128::from(cold.search);
    Ok(bytes.div_ceil(u128::from(rate)))
}

pub(super) fn support_cpu(cold: &Cold, rate: u64, budget: u64) -> Result<u128> {
    let support = support_ns(cold, rate)?;
    support
        .checked_mul(u128::from(budget))
        .map(|product| product.div_ceil(SUPPORT_DENOMINATOR))
        .ok_or_else(|| invalid("support CPU overflow"))
}

fn adjusted_online(arm: Arm, row: &Row) -> Result<u64> {
    if arm.reduces_online() {
        let saved = 4u64
            .checked_mul(row.h)
            .ok_or_else(|| invalid("stream online reduction overflow"))?;
        Ok(row
            .online
            .checked_sub(saved)
            .ok_or_else(|| invalid("stream online below 4H"))?)
    } else {
        Ok(row.online)
    }
}

fn adjusted_extra(arm: Arm, row: &Row) -> u64 {
    if arm.retains_extra() { row.extra } else { 0 }
}

fn handoffs(count: u64, install: u64) -> Result<u128> {
    check(count > 0, "zero handoff count")?;
    let per_decision = u128::from(count)
        .checked_mul(1 + u128::from(install))
        .ok_or_else(|| invalid("handoff overflow"))?;
    Ok(per_decision + u128::from(seals(count, SEAL_PERIOD)?))
}

pub(super) fn coefficients(
    row: &Row,
    point: &GridPoint,
    cold: &Cold,
    arm: Arm,
    vote: u64,
) -> Result<(u128, u128, u128, u128)> {
    check(
        row.count > 0 && row.budget > 0 && point.bytes_ns > 0,
        "invalid priced row or point",
    )?;
    let rate = u128::from(point.bytes_ns);
    let booked =
        u128::from(row.checks) * u128::from(point.check_ns) + 3 * u128::from(point.write_ns);
    let work = u128::from(row.work).div_ceil(rate);
    let online = u128::from(adjusted_online(arm, row)?).div_ceil(rate);
    let extra = u128::from(adjusted_extra(arm, row)).div_ceil(rate);
    let caller = u128::from(row.caller);
    let wire = u128::from(row.wire_ns);
    let flight = u128::from(point.flight_ns);
    let turns = u128::from(row.turns);
    let write = u128::from(point.write_ns);
    let fixed_elapsed = caller
        .checked_add(wire)
        .and_then(|value| value.checked_add(2 * flight * turns))
        .and_then(|value| value.checked_add(booked))
        .and_then(|value| value.checked_add(work))
        .and_then(|value| value.checked_add(online))
        .and_then(|value| value.checked_add(extra))
        .ok_or_else(|| invalid("fixed elapsed overflow"))?;
    let fixed_cpu = caller
        .checked_add(4 * booked)
        .and_then(|value| value.checked_add(work))
        .and_then(|value| value.checked_add(online))
        .and_then(|value| value.checked_add(extra))
        .ok_or_else(|| invalid("fixed CPU overflow"))?;
    let extra_bytes = combined_extra_ns(point.bytes_ns)?;
    let rotation = rotation_ns(row.g)?;
    let per_elapsed = fixed_elapsed
        .checked_add(extra_bytes)
        .and_then(|value| value.checked_add(rotation))
        .and_then(|value| value.checked_add(2 * flight))
        .and_then(|value| value.checked_add(write))
        .and_then(|value| value.checked_add(u128::from(WINDOW_ELAPSED_NS)))
        .and_then(|value| value.checked_add(u128::from(vote)))
        .ok_or_else(|| invalid("per-decision elapsed overflow"))?;
    let per_cpu = fixed_cpu
        .checked_add(extra_bytes)
        .and_then(|value| value.checked_add(4 * write))
        .and_then(|value| value.checked_add(u128::from(WINDOW_CPU_NS)))
        .ok_or_else(|| invalid("per-decision CPU overflow"))?;
    let count = u128::from(row.count);
    let support = support_cpu(cold, point.bytes_ns, row.budget)?;
    let local = u128::from(row.local);
    let time0 = local
        .checked_add(
            count
                .checked_mul(per_elapsed)
                .ok_or_else(|| invalid("row elapsed overflow"))?,
        )
        .ok_or_else(|| invalid("row elapsed overflow"))?;
    let cpu0 = local
        .checked_add(
            count
                .checked_mul(per_cpu)
                .ok_or_else(|| invalid("row CPU overflow"))?,
        )
        .and_then(|value| value.checked_add(support))
        .ok_or_else(|| invalid("row CPU overflow"))?;
    let slope = handoffs(row.count, arm.install_stages())?;
    let cpu_slope = slope
        .checked_mul(2)
        .ok_or_else(|| invalid("CPU handoff overflow"))?;
    Ok((time0, cpu0, slope, cpu_slope))
}

fn coefficient_fits(
    row: &Row,
    (time0, cpu0, time_slope, cpu_slope): (u128, u128, u128, u128),
    local: u64,
) -> Result<bool> {
    let add = u128::from(local);
    let time = time0
        .checked_add(
            time_slope
                .checked_mul(add)
                .ok_or_else(|| invalid("priced time overflow"))?,
        )
        .ok_or_else(|| invalid("priced time overflow"))?;
    let cpu = cpu0
        .checked_add(
            cpu_slope
                .checked_mul(add)
                .ok_or_else(|| invalid("priced CPU overflow"))?,
        )
        .ok_or_else(|| invalid("priced CPU overflow"))?;
    Ok(time <= u128::from(row.budget) && cpu <= u128::from(CONTEXTS) * u128::from(row.budget))
}

pub(super) fn evaluate_limit(rows: &[Row], quote: &Quote<'_>) -> Result<Limit> {
    check(rows.len() == 14, "lost D072 workload row")?;
    let mut coeffs = Vec::with_capacity(rows.len());
    for row in rows {
        coeffs.push(coefficients(
            row,
            quote.point,
            quote.cold,
            quote.arm,
            quote.vote,
        )?);
    }
    let mut worst: Option<(i128, usize, bool)> = None;
    for (index, (row, &coeff)) in rows.iter().zip(&coeffs).enumerate() {
        let (time0, cpu0, time_slope, cpu_slope) = coeff;
        let time0 = i128::try_from(time0).map_err(|_| invalid("priced time overflow"))?;
        let cpu0 = i128::try_from(cpu0).map_err(|_| invalid("priced CPU overflow"))?;
        let time_slope = i128::try_from(time_slope).map_err(|_| invalid("priced time slope"))?;
        let cpu_slope = i128::try_from(cpu_slope).map_err(|_| invalid("priced CPU slope"))?;
        let time_bound = (i128::from(row.budget) - time0).div_euclid(time_slope);
        let cpu_bound = (4 * i128::from(row.budget) - cpu0).div_euclid(cpu_slope);
        let bound = time_bound.min(cpu_bound);
        let cpu_binding = cpu_bound < time_bound;
        if worst.is_none_or(|(old, _, _)| bound < old) {
            worst = Some((bound, index, cpu_binding));
        }
    }
    let (bound, worst_index, cpu_binding) = worst.ok_or_else(|| invalid("empty workload"))?;
    let max_local_ns = u64::try_from(bound).ok();
    let next_ns = match max_local_ns {
        Some(value) => value
            .checked_add(1)
            .ok_or_else(|| invalid("priced boundary overflow"))?,
        None => 0,
    };
    let fits_at = |local: u64| -> Result<bool> {
        for (row, &coeff) in rows.iter().zip(&coeffs) {
            if !coefficient_fits(row, coeff, local)? {
                return Ok(false);
            }
        }
        Ok(true)
    };
    let zero_fits = fits_at(0)?;
    check(
        zero_fits == max_local_ns.is_some(),
        "priced zero boundary disagrees",
    )?;
    if let Some(last) = max_local_ns {
        check(fits_at(last)?, "priced last fit failed substitution")?;
        check(!fits_at(next_ns)?, "priced first failing neighbour fits")?;
        check(
            !coefficient_fits(&rows[worst_index], coeffs[worst_index], next_ns)?,
            "priced binding row fits next neighbour",
        )?;
    } else {
        check(
            !coefficient_fits(&rows[worst_index], coeffs[worst_index], 0)?,
            "priced binding row fits zero",
        )?;
    }
    let cold_fit = quote.cold_fit;
    let mut fits = [false; 4];
    for (index, local) in LOCAL_NS.iter().enumerate() {
        let pass = fits_at(*local)?;
        check(
            pass == max_local_ns.is_some_and(|last| last >= *local),
            "priced local menu disagrees with threshold",
        )?;
        fits[index] = cold_fit && pass;
    }
    let equal_pass = fits_at(quote.vote)?;
    check(
        equal_pass == max_local_ns.is_some_and(|last| last >= quote.vote),
        "priced equal-service check disagrees with threshold",
    )?;
    Ok(Limit {
        max_local_ns,
        next_ns,
        binding: rows[worst_index].label.clone(),
        cpu_binding,
        fits,
        equal_fit: cold_fit && equal_pass,
    })
}
