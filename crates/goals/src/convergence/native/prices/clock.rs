use super::input::{Cold, GridPoint, Row};
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Form {
    Native,
    Private,
}

impl Form {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::Private => "private",
        }
    }

    pub(super) fn stages(self) -> u64 {
        match self {
            Self::Native => 0,
            Self::Private => PRIVATE_STAGES,
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Limit {
    pub max_local_ns: Option<u64>,
    pub fits: [bool; 4],
    pub equal_fit: bool,
}

pub(super) struct Quote<'a> {
    pub point: &'a GridPoint,
    pub cold: &'a Cold,
    pub form: Form,
    pub cap: u64,
    pub cadence: u64,
    pub vote: u64,
    pub cold_fit: bool,
}

pub(super) fn seals(count: u64, cadence: u64) -> Result<u64> {
    check(count > 0 && cadence > 0, "invalid seal cadence")?;
    Ok(count.div_ceil(cadence))
}

pub(super) fn extra_work_ns(cap: u64, bytes_ns: u64) -> Result<u128> {
    check(bytes_ns > 0, "zero byte rate")?;
    let bytes = u128::from(EXTRA_BYTE_BASE) + 2 * u128::from(cap);
    Ok(bytes.div_ceil(u128::from(bytes_ns)))
}

pub(super) fn support_ns(cold: &Cold, bytes_ns: u64) -> Result<u128> {
    check(bytes_ns > 0, "zero byte rate")?;
    let bytes = u128::from(cold.hot)
        + u128::from(cold.audit)
        + u128::from(cold.repair)
        + 2 * u128::from(cold.search);
    Ok(bytes.div_ceil(u128::from(bytes_ns)))
}

fn support_cpu(cold: &Cold, bytes_ns: u64, budget: u64) -> Result<u128> {
    let support = support_ns(cold, bytes_ns)?;
    let product = support
        .checked_mul(u128::from(budget))
        .ok_or_else(|| invalid("support CPU overflow"))?;
    Ok(product.div_ceil(SUPPORT_DENOMINATOR))
}

fn booked(row: &Row, point: &GridPoint) -> u128 {
    u128::from(row.checks) * u128::from(point.check_ns)
        + u128::from(row.turns - row.checks) * u128::from(point.write_ns)
}

fn ceil_bytes(bytes: u64, bytes_ns: u64) -> u128 {
    u128::from(bytes).div_ceil(u128::from(bytes_ns))
}

pub(super) fn row_base(
    row: &Row,
    point: &GridPoint,
    cold: &Cold,
    form: Form,
    cap: u64,
    cadence: u64,
    vote: u64,
) -> Result<(u128, u128, u128, u128)> {
    check(
        row.count > 0 && row.turns >= row.checks && row.budget > 0 && point.bytes_ns > 0,
        "invalid priced row or point",
    )?;
    let booked = booked(row, point);
    let pass = ceil_bytes(row.work, point.bytes_ns);
    let online = ceil_bytes(row.online, point.bytes_ns);
    let layout_extra = ceil_bytes(row.extra, point.bytes_ns);
    let added = u128::from(row.auth_ns) + layout_extra;
    let elapsed_fixed = u128::from(row.caller)
        + u128::from(row.wire_ns)
        + 2 * u128::from(row.turns) * u128::from(point.flight_ns)
        + booked
        + pass
        + online
        + added;
    let cpu_fixed = u128::from(row.caller) + 4 * booked + pass + online + added;
    let extra_work = extra_work_ns(cap, point.bytes_ns)?;
    let window_elapsed = u128::from(ACTIVATION_NS) + u128::from(OBSERVATION_NS);
    let window_cpu = 2 * window_elapsed;
    let count = u128::from(row.count);
    let time_zero = u128::from(row.local)
        + count * (elapsed_fixed + extra_work + window_elapsed + u128::from(vote));
    let cpu_zero = u128::from(row.local)
        + count * (cpu_fixed + extra_work + window_cpu)
        + support_cpu(cold, point.bytes_ns, row.budget)?;
    let blocks = u128::from(seals(row.count, cadence)?);
    let stages = u128::from(form.stages());
    let time_slope = blocks + stages * count;
    let cpu_slope = 2 * blocks + 2 * stages * count;
    Ok((time_zero, cpu_zero, time_slope, cpu_slope))
}

fn row_fits_at(row: &Row, quote: &Quote<'_>, local: u64) -> Result<bool> {
    let (time_zero, cpu_zero, time_slope, cpu_slope) = row_base(
        row,
        quote.point,
        quote.cold,
        quote.form,
        quote.cap,
        quote.cadence,
        quote.vote,
    )?;
    let add = u128::from(local);
    let time = time_zero
        .checked_add(
            time_slope
                .checked_mul(add)
                .ok_or_else(|| invalid("priced time overflow"))?,
        )
        .ok_or_else(|| invalid("priced time overflow"))?;
    let cpu = cpu_zero
        .checked_add(
            cpu_slope
                .checked_mul(add)
                .ok_or_else(|| invalid("priced CPU overflow"))?,
        )
        .ok_or_else(|| invalid("priced CPU overflow"))?;
    Ok(time <= u128::from(row.budget) && cpu <= 4 * u128::from(row.budget))
}

fn all_fit_at(rows: &[Row], quote: &Quote<'_>, local: u64) -> Result<bool> {
    for row in rows {
        if !row_fits_at(row, quote, local)? {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(super) fn evaluate_limit(rows: &[Row], quote: &Quote<'_>) -> Result<Limit> {
    check(rows.len() == 14, "lost priced workload row")?;
    let mut worst: Option<(i128, usize)> = None;
    for (index, row) in rows.iter().enumerate() {
        let (time_zero, cpu_zero, time_slope, cpu_slope) = row_base(
            row,
            quote.point,
            quote.cold,
            quote.form,
            quote.cap,
            quote.cadence,
            quote.vote,
        )?;
        let time_zero = i128::try_from(time_zero).map_err(|_| invalid("priced time overflow"))?;
        let cpu_zero = i128::try_from(cpu_zero).map_err(|_| invalid("priced CPU overflow"))?;
        let time_slope = i128::try_from(time_slope).map_err(|_| invalid("priced time slope"))?;
        let cpu_slope = i128::try_from(cpu_slope).map_err(|_| invalid("priced CPU slope"))?;
        let time_room = i128::from(row.budget) - time_zero;
        let cpu_room = 4 * i128::from(row.budget) - cpu_zero;
        let time_bound = time_room.div_euclid(time_slope);
        let cpu_bound = cpu_room.div_euclid(cpu_slope);
        let bound = time_bound.min(cpu_bound);
        if worst.is_none_or(|(old, _)| bound < old) {
            worst = Some((bound, index));
        }
    }
    let (bound, worst_index) = worst.ok_or_else(|| invalid("empty priced workload"))?;
    let max_local_ns = u64::try_from(bound).ok();
    let next_ns = match max_local_ns {
        Some(value) => value
            .checked_add(1)
            .ok_or_else(|| invalid("priced boundary overflow"))?,
        None => 0,
    };
    let zero_fits = all_fit_at(rows, quote, 0)?;
    check(
        zero_fits == max_local_ns.is_some(),
        "priced zero boundary disagrees",
    )?;
    if let Some(last) = max_local_ns {
        check(
            all_fit_at(rows, quote, last)?,
            "priced last fit failed substitution",
        )?;
        check(
            !all_fit_at(rows, quote, next_ns)?,
            "priced first failing neighbour fits",
        )?;
        check(
            !row_fits_at(&rows[worst_index], quote, next_ns)?,
            "priced binding row fits next neighbour",
        )?;
    } else {
        check(
            !row_fits_at(&rows[worst_index], quote, 0)?,
            "priced binding row fits zero",
        )?;
    }
    let mut fits = [false; 4];
    for (index, local) in LOCAL_NS.iter().enumerate() {
        let pass = all_fit_at(rows, quote, *local)?;
        check(
            pass == max_local_ns.is_some_and(|last| last >= *local),
            "priced local menu disagrees with threshold",
        )?;
        fits[index] = quote.cold_fit && pass;
    }
    let equal_pass = all_fit_at(rows, quote, quote.vote)?;
    check(
        equal_pass == max_local_ns.is_some_and(|last| last >= quote.vote),
        "priced equal-service check disagrees with threshold",
    )?;
    Ok(Limit {
        max_local_ns,
        fits,
        equal_fit: quote.cold_fit && equal_pass,
    })
}
