//! Bound distinct physical checks in the D052 audit, with directed arithmetic.
use super::*;
use std::collections::BTreeMap;

const Q: u128 = 423_729;
const T: u128 = 2_592_000;
const HITS: u128 = Q * T;
const SCALE: u128 = 1_000_000_000_000;
const INTERNAL: u128 = 1_000_000_000_000_000_000;
const INTERNAL_PER_SCALE: u128 = INTERNAL / SCALE;
const SCALE_SQ: u128 = SCALE * SCALE;
const MAX_GENERATIONS: u128 = 1_000_000_000_000;
const MAX_ROUTE_BYTES: u128 = 1 << 40;
const MAX_SITES: u128 = 1_000_000;

fn add(a: u128, b: u128, msg: &str) -> Result<u128> {
    a.checked_add(b).ok_or_else(|| bad(msg))
}

fn mul(a: u128, b: u128, msg: &str) -> Result<u128> {
    a.checked_mul(b).ok_or_else(|| bad(msg))
}

fn ceil_div(a: u128, b: u128) -> Result<u128> {
    require(b > 0, "coverage: zero divisor")?;
    Ok(a.div_ceil(b))
}

fn narrow(value: u128) -> Result<u64> {
    u64::try_from(value).map_err(|_| bad("coverage: output exceeds u64"))
}

fn probability_bounds(m: u128, g: u128) -> Result<(u128, u128)> {
    require(
        g > 0 && g <= MAX_GENERATIONS,
        "coverage: generations out of range",
    )?;
    if m == 0 {
        return Ok((0, 0));
    }
    let cap = mul(2, g, "coverage: probability overflow")?;
    let effective = m.min(cap);
    let limit = effective.min(12) as usize;
    let terms = term_bounds(effective, g, limit)?;
    let (lower_lo, _) = partial_sum(&terms, limit)?;
    let upper_count = if effective <= 11 { limit } else { 11 };
    let (_, upper_hi) = partial_sum(&terms, upper_count)?;
    let lower = lower_lo.clamp(0, INTERNAL as i128) as u128;
    let upper_raw = if m > cap {
        INTERNAL
    } else {
        upper_hi.clamp(0, INTERNAL as i128) as u128
    };
    let upper = upper_raw.max(lower);
    let lo = (lower / INTERNAL_PER_SCALE).min(SCALE);
    let hi = ceil_div(upper, INTERNAL_PER_SCALE)?.min(SCALE);
    Ok((lo, hi.max(lo)))
}

fn term_bounds(m: u128, g: u128, limit: usize) -> Result<Vec<(u128, u128)>> {
    let mut out = Vec::with_capacity(limit);
    if m == 0 || limit == 0 {
        return Ok(out);
    }
    let product = mul(m, INTERNAL, "coverage: probability overflow")?;
    let mut lo = product / g;
    let mut hi = ceil_div(product, g)?;
    out.push((lo, hi));
    for j in 2..=limit {
        let j = j as u128;
        if j > m {
            break;
        }
        let factor = m - j + 1;
        let denominator = mul(j, g, "coverage: probability overflow")?;
        let lower_product = mul(lo, factor, "coverage: probability overflow")?;
        let upper_product = mul(hi, factor, "coverage: probability overflow")?;
        lo = lower_product / denominator;
        hi = ceil_div(upper_product, denominator)?;
        out.push((lo, hi));
    }
    Ok(out)
}

fn partial_sum(terms: &[(u128, u128)], limit: usize) -> Result<(i128, i128)> {
    let mut lo = 0i128;
    let mut hi = 0i128;
    for (index, &(tl, th)) in terms.iter().take(limit).enumerate() {
        let tl = i128::try_from(tl).map_err(|_| bad("coverage: probability overflow"))?;
        let th = i128::try_from(th).map_err(|_| bad("coverage: probability overflow"))?;
        if index % 2 == 0 {
            lo = lo
                .checked_add(tl)
                .ok_or_else(|| bad("coverage: sum overflow"))?;
            hi = hi
                .checked_add(th)
                .ok_or_else(|| bad("coverage: sum overflow"))?;
        } else {
            lo = lo
                .checked_sub(th)
                .ok_or_else(|| bad("coverage: sum underflow"))?;
            hi = hi
                .checked_sub(tl)
                .ok_or_else(|| bad("coverage: sum underflow"))?;
        }
    }
    Ok((lo, hi))
}

fn successor(slot: usize, k: usize) -> usize {
    if slot % 8 != 7 {
        slot + 1
    } else {
        slot + 8 * k - 7
    }
}

fn floor_split(g: u128, factor: u128, sum: u128) -> Result<u128> {
    let product = mul(g, factor, "coverage: split overflow")?;
    let whole_cycles = product / T;
    let remainder = product % T;
    let scaled = mul(whole_cycles, sum, "coverage: split overflow")?;
    let whole = scaled / SCALE_SQ;
    let residual = scaled % SCALE_SQ;
    let a = mul(residual, T, "coverage: split overflow")?;
    let b = mul(remainder, sum, "coverage: split overflow")?;
    let fraction = add(a, b, "coverage: split overflow")?;
    let denominator = mul(T, SCALE_SQ, "coverage: split overflow")?;
    add(whole, fraction / denominator, "coverage: split overflow")
}

fn slot_width(writes: u128) -> u32 {
    let mut width = 0u32;
    let mut span = 1u128;
    while span < writes {
        span <<= 1;
        width += 1;
    }
    width
}

fn counts_json<V: std::fmt::Display>(items: impl Iterator<Item = (V, usize)>) -> Value {
    let map = items
        .map(|(key, count)| (key.to_string(), count))
        .collect::<BTreeMap<String, usize>>();
    json!(map)
}

pub(super) fn bounds(
    t: &access::Trace,
    writes: usize,
    k: usize,
    generations: u64,
    route_bytes: u64,
    sites: u64,
    versions: usize,
) -> Result<Value> {
    require(
        writes > 0 && writes <= u16::MAX as usize && versions > 0 && versions <= u16::MAX as usize,
        "coverage: writes or versions out of range",
    )?;
    require(
        t.answers.len() == versions,
        "coverage: answers do not match versions",
    )?;
    require(k == 2 || k == 3, "coverage: invalid sector code width")?;
    let g = u128::from(generations);
    require(
        generations > 0 && g <= MAX_GENERATIONS,
        "coverage: generations out of range",
    )?;
    let route = u128::from(route_bytes);
    require(
        route_bytes <= MAX_ROUTE_BYTES as u64,
        "coverage: route bytes out of range",
    )?;
    let sites = u128::from(sites);
    require(
        (2..=MAX_SITES).contains(&sites),
        "coverage: site count out of range",
    )?;

    let mut counts = BTreeMap::<usize, usize>::new();
    let mut cycle = Vec::new();
    for slot in &t.answers {
        if let Some(index) = *slot {
            require(index < writes, "coverage: physical slot out of range")?;
            let count = counts.entry(index).or_insert(0);
            *count = count
                .checked_add(1)
                .ok_or_else(|| bad("coverage: trace count overflow"))?;
            cycle.push(index);
        }
    }
    let hit_count = cycle.len();
    require(hit_count > 0, "coverage: no positive hits in trace")?;
    let coordinates = counts.len();

    let cycle_len = hit_count as u128;
    let complete_cycles = HITS / cycle_len;
    let prefix_len = (HITS % cycle_len) as usize;
    let mut prefix = BTreeMap::<usize, usize>::new();
    for &slot in cycle.iter().take(prefix_len) {
        let count = prefix.entry(slot).or_insert(0);
        *count = count
            .checked_add(1)
            .ok_or_else(|| bad("coverage: prefix count overflow"))?;
    }

    let mut trace_histogram = BTreeMap::<usize, usize>::new();
    for &count in counts.values() {
        let item = trace_histogram.entry(count).or_insert(0);
        *item = item
            .checked_add(1)
            .ok_or_else(|| bad("coverage: histogram overflow"))?;
    }

    let mut bounds: Vec<Option<(u128, u128)>> = vec![None; writes];
    let mut monthly_histogram = BTreeMap::<u128, usize>::new();
    let mut sum_low = 0u128;
    let mut sum_high = 0u128;
    let mut total_multiplicity = 0u128;
    for (&slot, &occurrences) in &counts {
        let extra = prefix.get(&slot).copied().unwrap_or(0) as u128;
        let m = add(
            mul(
                complete_cycles,
                occurrences as u128,
                "coverage: multiplicity overflow",
            )?,
            extra,
            "coverage: multiplicity overflow",
        )?;
        total_multiplicity = add(total_multiplicity, m, "coverage: multiplicity overflow")?;
        let item = monthly_histogram.entry(m).or_insert(0);
        *item = item
            .checked_add(1)
            .ok_or_else(|| bad("coverage: histogram overflow"))?;
        let probability = probability_bounds(m, g)?;
        bounds[slot] = Some(probability);
        sum_low = add(sum_low, probability.0, "coverage: distinct sum overflow")?;
        sum_high = add(sum_high, probability.1, "coverage: distinct sum overflow")?;
    }
    require(
        total_multiplicity == HITS,
        "coverage: cycle multiplicity does not match horizon",
    )?;

    let milli_denominator = SCALE / 1000;
    let distinct_lower_milli = sum_low / milli_denominator;
    let distinct_upper_milli = ceil_div(sum_high, milli_denominator)?;

    let data_denominator = mul(SCALE, T, "coverage: ceiling overflow")?;
    let data_numerator = mul(
        mul(g, 512, "coverage: ceiling overflow")?,
        sum_high,
        "coverage: ceiling overflow",
    )?;
    let data_ceiling_bps = ceil_div(data_numerator, data_denominator)?;

    let one_key_ceiling_bps = if t.routes > 0 {
        ceil_div(mul(g, route, "coverage: route ceiling overflow")?, T)?
    } else {
        0
    };
    let selected_ceiling_bps = add(
        data_ceiling_bps,
        one_key_ceiling_bps,
        "coverage: selected ceiling overflow",
    )?;
    let three_keys = mul(
        3,
        one_key_ceiling_bps,
        "coverage: rotating ceiling overflow",
    )?;
    let rotating_ceiling_bps = add(
        data_ceiling_bps,
        three_keys,
        "coverage: rotating ceiling overflow",
    )?;

    let mut split_sum = 0u128;
    for slot in 0..writes {
        let Some((lower, _)) = bounds[slot] else {
            continue;
        };
        let next = successor(slot, k);
        if next >= writes {
            continue;
        }
        let upper_next = bounds[next].map(|(_, upper)| upper).unwrap_or(0);
        let missing = SCALE.saturating_sub(upper_next);
        let contribution = mul(lower, missing, "coverage: split probability overflow")?;
        split_sum = add(split_sum, contribution, "coverage: split sum overflow")?;
    }
    let split_floor_bps = floor_split(g, 64, split_sum)?;

    let base = data_ceiling_bps.saturating_sub(split_floor_bps);
    let weighted_ceil = ceil_div(
        mul(base, sites - 2, "coverage: balanced ceiling overflow")?,
        sites,
    )?;
    let balanced_rotating_ceiling_bps = add(
        weighted_ceil,
        three_keys,
        "coverage: balanced ceiling overflow",
    )?;

    let mut whole_pages = 0;
    for page in bounds.as_chunks::<8>().0 {
        let mut p = SCALE;
        for cell in page {
            p = (p * cell.map_or(0, |(_, hi)| hi)).div_ceil(SCALE);
        }
        whole_pages += p;
    }
    let page_ceiling = (g * 4096 * whole_pages).div_ceil(data_denominator);
    let versions_u = versions as u128;
    let dense_bytes = mul(
        ceil_div(versions_u, 8)?,
        g,
        "coverage: dense record overflow",
    )?;
    let complete_pages = (writes as u128) / 8;
    let hierarchical_bytes = mul(
        ceil_div(complete_pages, 8)?,
        g,
        "coverage: hierarchical record overflow",
    )?;
    let bits = slot_width(writes as u128);
    let sparse_denominator = mul(SCALE, 8, "coverage: sparse record overflow")?;
    let (sparse_bytes_lower, sparse_bytes_upper) = if bits == 0 {
        (0, 0)
    } else {
        let lower_numerator = mul(
            mul(g, sum_low, "coverage: sparse record overflow")?,
            u128::from(bits),
            "coverage: sparse record overflow",
        )?;
        let upper_numerator = mul(
            mul(g, sum_high, "coverage: sparse record overflow")?,
            u128::from(bits),
            "coverage: sparse record overflow",
        )?;
        (
            lower_numerator / sparse_denominator,
            ceil_div(upper_numerator, sparse_denominator)?,
        )
    };

    Ok(json!({
        "hit_count": narrow(hit_count as u128)?,
        "coordinates": narrow(coordinates as u128)?,
        "histogram": counts_json(trace_histogram.iter().map(|(k, v)| (*k, *v))),
        "monthly_histogram": counts_json(monthly_histogram.iter().map(|(k, v)| (*k, *v))),
        "distinct_lower_milli": narrow(distinct_lower_milli)?,
        "distinct_upper_milli": narrow(distinct_upper_milli)?,
        "data_ceiling_bps": narrow(data_ceiling_bps)?,
        "one_key_ceiling_bps": narrow(one_key_ceiling_bps)?,
        "selected_ceiling_bps": narrow(selected_ceiling_bps)?,
        "rotating_ceiling_bps": narrow(rotating_ceiling_bps)?,
        "split_floor_bps": narrow(split_floor_bps)?,
        "balanced_rotating_ceiling_bps": narrow(balanced_rotating_ceiling_bps)?,
        "dense_bytes": narrow(dense_bytes)?,
        "hierarchical_bytes": narrow(hierarchical_bytes)?,
        "complete_page_ceiling_bps": narrow(page_ceiling)?,
        "sparse_slot_bits": narrow(u128::from(bits))?,
        "sparse_bytes_lower": narrow(sparse_bytes_lower)?,
        "sparse_bytes_upper": narrow(sparse_bytes_upper)?,
    }))
}

#[cfg(test)]
mod tests;
