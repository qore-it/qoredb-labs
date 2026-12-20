use super::model::{LOCAL, Point, Row};

const COMBINED_EXTRA_BYTES: i128 = 225_280;
const ROTATION_BYTES: i128 = 31_232;
const WINDOW_ELAPSED: i128 = 1_500;
const WINDOW_CPU: i128 = 3_000;
const SUPPORT_DENOMINATOR: i128 = 800_000_000;
const CONTEXTS: i128 = 4;
const SEAL_PERIOD: i128 = 3;
const D070_HOT: i128 = 2_469_986_304;
const D070_AUDIT: i128 = 82_332_877;
const D070_REPAIR: i128 = 117_618_396;
const D070_SEARCH: i128 = 835_584_000;

fn ceil(num: i128, den: i128) -> Result<i128, String> {
    if den <= 0 || num < 0 {
        return Err("invalid positive division".into());
    }
    Ok((num + den - 1) / den)
}

fn coefficients(row: &Row, p: Point, vote: u64) -> Result<(i128, i128, i128, i128), String> {
    if row.count == 0 || row.budget == 0 || p.bytes_ns == 0 || row.turns < row.checks {
        return Err("invalid priced row or point".into());
    }
    let rate = i128::from(p.bytes_ns);
    let count = i128::from(row.count);
    let budget = i128::from(row.budget);
    let booked = i128::from(row.checks) * i128::from(p.check_ns)
        + i128::from(row.turns - row.checks) * i128::from(p.write_ns);
    let work = ceil(i128::from(row.work), rate)?;
    let online = ceil(i128::from(row.online), rate)?;
    let extra = ceil(i128::from(row.extra), rate)?;
    let caller = i128::from(row.caller);
    let wire = i128::from(row.wire_ns);
    let flight = i128::from(p.flight_ns);
    let write = i128::from(p.write_ns);
    let turns = i128::from(row.turns);
    let fixed_elapsed = caller + wire + 2 * flight * turns + booked + work + online + extra;
    let fixed_cpu = caller + 4 * booked + work + online + extra;
    let extra_bytes = ceil(COMBINED_EXTRA_BYTES, rate)?;
    let rotation = ceil(ROTATION_BYTES * 8, i128::from(row.g))?;
    let per_elapsed = fixed_elapsed
        + extra_bytes
        + rotation
        + 2 * flight
        + write
        + WINDOW_ELAPSED
        + i128::from(vote);
    let per_cpu = fixed_cpu + extra_bytes + 4 * write + WINDOW_CPU;
    let support_ns = ceil(D070_HOT + D070_AUDIT + D070_REPAIR + 2 * D070_SEARCH, rate)?;
    let support_cpu = ceil(support_ns * budget, SUPPORT_DENOMINATOR)?;
    let time0 = i128::from(row.local) + count * per_elapsed;
    let cpu0 = i128::from(row.local) + count * per_cpu + support_cpu;
    let blocks = ceil(count, SEAL_PERIOD)?;
    let slope = count + blocks;
    Ok((time0, cpu0, slope, 2 * slope))
}

fn row_fits(row: &Row, coeff: (i128, i128, i128, i128), local: u64) -> bool {
    let d = i128::from(local);
    let (time0, cpu0, time_slope, cpu_slope) = coeff;
    time0 + time_slope * d <= i128::from(row.budget)
        && cpu0 + cpu_slope * d <= CONTEXTS * i128::from(row.budget)
}

pub(crate) struct Limit {
    pub max: Option<u64>,
    pub fits: [bool; 4],
    pub cpu_binding: bool,
}

pub(crate) fn evaluate(rows: &[Row], p: Point, vote: u64) -> Result<Limit, String> {
    if rows.len() != 14 {
        return Err("lost D073 workload row".into());
    }
    let mut coeffs = Vec::with_capacity(rows.len());
    for row in rows {
        coeffs.push(coefficients(row, p, vote)?);
    }
    let all_fit = |local: u64| {
        rows.iter()
            .zip(&coeffs)
            .all(|(row, &c)| row_fits(row, c, local))
    };
    let mut lo = 0;
    let mut hi = rows
        .iter()
        .map(|r| r.budget)
        .min()
        .ok_or("empty workload")?
        + 1;
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if all_fit(mid) {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    let max = lo.checked_sub(1);
    if all_fit(lo) || max.is_some_and(|last| !all_fit(last)) {
        return Err("substitution failed across price boundary".into());
    }
    let cpu_binding = rows.iter().zip(&coeffs).any(|(row, &(_, cpu, _, slope))| {
        cpu + slope * i128::from(lo) > CONTEXTS * i128::from(row.budget)
    });
    let mut fits = [false; 4];
    for (index, local) in LOCAL.into_iter().enumerate() {
        let pass = all_fit(local);
        if pass != max.is_some_and(|last| last >= local) {
            return Err("local menu disagrees with threshold".into());
        }
        fits[index] = pass;
    }
    let pass = all_fit(vote);
    if pass != max.is_some_and(|last| last >= vote) {
        return Err("vote menu disagrees with threshold".into());
    }
    Ok(Limit {
        max,
        fits,
        cpu_binding,
    })
}

pub(crate) fn extra_bytes(
    early: &[Row],
    late: &[Row],
    p: Point,
    vote: u64,
    local: u64,
) -> Result<u64, String> {
    let mut extra = 0;
    loop {
        for row in early.iter().chain(late) {
            let mut priced = row.clone();
            priced.online += extra;
            if !row_fits(&priced, coefficients(&priced, p, vote)?, local) {
                return extra
                    .checked_sub(1)
                    .ok_or_else(|| "unfunded survivor".into());
            }
        }
        extra += 1;
        if extra > 262144 {
            return Err("unbounded extra bytes".into());
        }
    }
}
