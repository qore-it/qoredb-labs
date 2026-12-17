//! Cold file-page pressure, independent of cache state during the run.
use super::*;
use crate::bench_domains::renew::pricing::arithmetic::{scale, sub};

const PAGE: u64 = 4096;

#[derive(Default)]
struct Counts {
    calls: u64,
    bytes: u64,
    pages: u64,
    queries: u64,
    distinct: BTreeSet<(usize, usize, usize, u64)>,
}

impl Counts {
    fn spans(
        layout: &Layout,
        packed: &Packed,
        tasks: &[points::Task],
        anchors: &[bool],
        lanes: usize,
        block: bool,
        mask: u8,
    ) -> Result<Self> {
        let mut result = Self::default();
        let mut pos = 0;
        for &extra in anchors {
            let mut group = BTreeSet::new();
            for _ in 0..=usize::from(extra) {
                let t = tasks
                    .get(pos)
                    .ok_or_else(|| invalid("missing page request"))?;
                pos += 1;
                let unit = layout.unit[t.base];
                let pack = packed.packs.partition_point(|r| r.end <= unit);
                let low = t.offset / 2;
                let high = add(t.offset, t.size, "frame endpoint")?.div_ceil(2);
                let mut roles = 0;
                for &slot in &layout.roles[t.base] {
                    if mask & (1 << (slot / 2)) != 0 {
                        continue;
                    }
                    let base = packed.start[unit][slot] + layout.prior[t.base][slot];
                    let (sizes, origins) = segments(base, layout.row[t.base], lanes);
                    for lane in 0..lanes {
                        let (at, len) = if block {
                            let start = origins[lane];
                            (
                                part(base, lanes, lane) + low.saturating_sub(start),
                                overlap(low, high, start, start + sizes[lane]),
                            )
                        } else {
                            (
                                part(base + low, lanes, lane),
                                residue(base + low, high - low, lanes, lane),
                            )
                        };
                        if len == 0 {
                            continue;
                        }
                        let end = add(at, len, "physical span")?;
                        ensure(
                            end <= part(packed.lengths[pack][slot], lanes, lane),
                            "read crosses a container",
                        )?;
                        result.calls += 1;
                        result.bytes = add(result.bytes, len, "point spans")?;
                        for page in at / PAGE..end.div_ceil(PAGE) {
                            result.pages += 1;
                            group.insert((pack, slot, lane, page));
                        }
                    }
                    roles += 1;
                    if roles == 2 {
                        break;
                    }
                }
                ensure(roles == 2, "insufficient roles for page sensitivity")?;
            }
            result.queries += group.len() as u64;
            result.distinct.extend(group);
        }
        ensure(pos == tasks.len(), "excess page requests")?;
        Ok(result)
    }
}

pub(in crate::bench_domains::renew::cells::containers) fn pressure(
    a: &Arm<'_>,
    shape: &shape::Shape,
    lanes: usize,
    block: bool,
    v: &Value,
    prior: &Value,
) -> Result<Value> {
    let layout = Layout::from_arm(a)?;
    let packed = Packed::from(&layout, shape)?;
    let tasks = points::tasks(a)?;
    let anchors: Vec<_> = a
        .run
        .subject
        .inventory
        .frames
        .iter()
        .map(|f| f.anchor.is_some())
        .collect();
    let read = |mask| Counts::spans(&layout, &packed, &tasks, &anchors, lanes, block, mask);
    let healthy = read(0)?;
    let io = &v["probe"]["probe"]["point_cells"];
    ensure(
        io["reads"] == healthy.calls && io["read_bytes"] == healthy.bytes,
        "physical pages disagree with point traffic",
    )?;
    let mut worst = healthy.queries;
    for mask in 1u8..16 {
        if mask.count_ones() > 2 {
            continue;
        }
        let alternative = read(mask)?;
        ensure(
            alternative.bytes == healthy.bytes,
            "degraded span volume changed",
        )?;
        worst = worst.max(alternative.queries);
    }
    let price = &v["pricing"];
    let baseline = &prior["pricing"];
    let billed = &price["container"];
    let shared = number(&billed["single"], "with_split_bps")?;
    let other = sub(
        shared,
        number(&price["foreground"], "point_bps")?,
        "non-point rates",
    )?;
    let fixed = add(
        number(&baseline["point"], "proof_bytes")?,
        number(&baseline["point"], "visit_bytes")?,
        "point proofs",
    )?;
    let address = number(billed, "point_address_bytes")?;
    let logical = number(&baseline["evidence"]["arm"], "logical_bytes")?;
    let payload = number(&baseline["budget"], "point_payload_bps")?;
    let plan = |data: u64, index: u64| -> Result<u64> {
        let sample = add(add(fixed, data, "measured point")?, index, "address")?;
        add(
            other,
            scale(sample, payload, logical, "page rate")?,
            "cold shared traffic",
        )
    };
    ensure(
        plan(healthy.bytes, address)? == shared,
        "point rate does not reprice",
    )?;
    let pages = |n| mul(PAGE, n, "page volume");
    let best = plan(pages(2 * anchors.len() as u64)?, 0)?;
    let cold = plan(pages(healthy.queries)?, address)?;
    let all = plan(pages(healthy.pages)?, pages(tasks.len() as u64)?)?;
    let cap = number(&price["budget"], "usable_shared_150_bps")?;
    let link =
        number(&price["single"], "link_bps")? <= number(&price["budget"], "quarter_link_150_bps")?;
    let fits = |n| link && n <= cap;
    let allowance = allowance_ppm(shared, cold, cap);
    Ok(
        json!({"lanes":lanes,"mode":v["mode"],"page_bytes":PAGE,"point_calls":healthy.calls,
        "per_call_pages":healthy.pages,"per_query_pages":healthy.queries,"distinct_pages":healthy.distinct.len(),
        "worst_degraded_pages":worst,"byte_bps":shared,"ideal_two_page_bps":best,"cold_data_bps":cold,
        "degraded_cold_data_bps":plan(pages(worst)?,address)?,"cold_with_index_bps":all,
        "ideal_fits":fits(best),"cold_fits":fits(cold),"cold_with_index_fits":fits(all),
        "affordable_extra_fraction_ppm":allowance,"planning_only":true,"qualification":"none",
        "assumptions":["preserve single-device priority, split at growth and 1.5x provision with quarter-rate helper",
        "ideal: two file pages per query and free address lookups; cold data: exact file pages, sharing inside each query only",
        "cold with index: charge all pages per span plus one catalog page per address; not a measured cache hit ratio or physical I/O"]}),
    )
}

fn allowance_ppm(base: u64, cold: u64, cap: u64) -> u64 {
    if cap < base {
        return 0;
    }
    if cap >= cold {
        return 1_000_000;
    }
    (u128::from(cap - base) * 1_000_000 / u128::from(cold - base)) as u64
}

#[test]
fn page_crossings_and_anchor_reuse_are_local_to_the_query() {
    let layout = Layout::new(&[vec![0, 2, 4, 6]], &[16_384], &[1]).unwrap();
    let packed = Packed::new(
        &layout,
        std::slice::from_ref(&(0..1)),
        &[[8192, 0, 8192, 0, 8192, 0, 8192, 0]],
    )
    .unwrap();
    let task = |offset, size| points::Task {
        base: 0,
        offset,
        size,
    };
    let requests = [task(8190, 4), task(0, 16), task(0, 16)];
    let count = |lanes, block| {
        Counts::spans(&layout, &packed, &requests, &[true, false], lanes, block, 0).unwrap()
    };
    let flat = count(1, false);
    assert_eq!(
        (flat.calls, flat.pages, flat.queries, flat.distinct.len()),
        (6, 8, 6, 4)
    );
    let range = count(4, true);
    assert_eq!(
        (
            range.calls,
            range.pages,
            range.queries,
            range.distinct.len()
        ),
        (8, 8, 8, 6)
    );
    assert_eq!(range.bytes, flat.bytes);
    assert_eq!(count(4, false).calls, 20);
}

#[test]
fn interpolation_never_rounds_up_or_claims_negative_budget() {
    assert_eq!(allowance_ppm(100, 103, 101), 333_333);
    assert_eq!(allowance_ppm(101, 102, 100), 0);
    assert_eq!(allowance_ppm(1, 1, 1), 1_000_000);
    assert_eq!(allowance_ppm(0, u64::MAX, u64::MAX - 1), 999_999);
}
