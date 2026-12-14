//! Per-deployment bill for one measured Weave depth row.
use super::*;

fn miss(pack: &Pack, ppm: u128, cold: u128) -> u128 {
    (query(pack.locator_width) * cold * ppm).div_ceil(ONE)
}

pub(super) fn ppm_limit(one: u128, fits: impl Fn(u128) -> bool) -> Option<u128> {
    if !fits(0) {
        return None;
    }
    let (mut lo, mut hi) = (0, one + 1);
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if fits(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Some(lo)
}

fn limit(case: &Case, pack: &Pack, cold: u128, base: u128) -> Result<Option<u128>> {
    if pack.locator_width == 0 || cold == 0 {
        return Err("unpriced map path".into());
    }
    let fits = |ppm| case.price(base + miss(pack, ppm, cold)).fits;
    let bound = match ppm_limit(ONE, fits) {
        Some(bound) => bound,
        None => return Ok(None),
    };
    if !fits(bound) || bound < ONE && fits(bound + 1) {
        return Err("ppm bound not tight".into());
    }
    Ok(Some(bound))
}

pub(super) fn head(runs: u128, pages: u128) -> u128 {
    128 * runs + 16 * 64 + 32 * (5 * runs + pages)
}

pub(super) struct Inventory {
    pub build_h: u128,
    pub aux_pages: u128,
    pub feed_pages: u128,
    pub prefix_h: u128,
    pub prefix_runs: u128,
}

pub(super) fn inventory(row: &DepthRow, online: bool, churn: bool) -> Inventory {
    let r = row.runs;
    let sum_runs = r * (r + 1) / 2;
    let prefix_h = 128 * sum_runs + 1024 * r + 32 * (5 * sum_runs + row.prefix_pages);
    let (build_h, aux_pages, feed_pages) = if online && !churn {
        (prefix_h, 5 * sum_runs + row.prefix_pages, 5 * sum_runs)
    } else {
        (head(r, row.pages), 5 * r + row.pages, 5 * r)
    };
    Inventory {
        build_h,
        aux_pages,
        feed_pages,
        prefix_h,
        prefix_runs: sum_runs,
    }
}

pub(super) fn group(
    row: &DepthRow,
    old: &Previous,
    grid: &crate::Grid,
    online: bool,
) -> Result<Value> {
    let r = row.runs;
    let pb = u128::from(old.pb);
    let groups = (pb * 10_000_000_000).div_ceil(576 * r);
    let h = head(r, row.pages);
    let roots = 64 * r;
    let inv = inventory(row, online, old.churn);
    let width = u128::from(old.pack.locator_width);
    let (pen_h, pen_pages, pen_bytes) = if online && r > 1 {
        (head(r - 1, row.old_pages), row.old_pages, row.old_bytes)
    } else {
        (0, 0, 0)
    };
    // Only directory generations overlap. Data roots and feeds are immutable.
    let aux_pages = 5 * r + row.pages + pen_pages;
    let aux_bytes = aux_pages * width;
    let cold_extra = h + pen_h + (aux_bytes * 4096).div_ceil(4160);
    let resident_single = h + roots + row.key_bytes + pen_h + pen_bytes;
    let resident = resident_single * groups;

    let levels: u128 = if groups <= 1 {
        0
    } else {
        u128::from((groups - 1).ilog2() + 1)
    };
    let refresh = (128 * r * groups).div_ceil(30 * 86400);
    let lookup = 16 * (levels + 1) + 128 + 32 + 352 + 16 + row.work;
    let query_memory = (QUERY * lookup).div_ceil(4096);
    let tree = row.layout == "Order" || row.layout == "Pruned";
    let line_lookup = if tree { lookup + 7 * row.work } else { lookup };
    let node_memory = (QUERY * line_lookup).div_ceil(4096);
    let write_meta = inv.build_h + inv.aux_pages * width;
    let replay_bytes = inv.feed_pages * 4096;

    let z = old.policy();
    let base = old.pack.read_increment;
    let mut masks = [0u64; 6];
    let mut ceilings: Vec<Option<u128>> = vec![];
    let mut receipts = vec![];
    for i in 0..48 {
        let input = grid.get(&(old.pb, old.slow, i)).ok_or("wrong calendar")?;
        let prior = Star::new(
            &frontier::stats(1024, Shape::Shift),
            Shape::Shift,
            z.layout,
            z.raw,
        )
        .frame(z.raw, input.bulk);
        let m = u128::from(input.bulk);
        let mut change = z.adjust(&old.pack, input.bulk, prior.bodies);
        let body = u64::try_from((m * cold_extra).div_ceil(576 * r))?;
        change.body = change.body.checked_add(body).ok_or("body overflow")?;
        let cold = lifetime::bill(&input.calendar, old.slow, change.body);
        let mut oracle = prior.check(&cold, pb, old.slow, true);
        let hz = 100 * m;
        let add = 32 * hz;
        let denom = if old.churn { 1 } else { 576 * r };
        let build = (hz * write_meta).div_ceil(denom);
        let replay = (hz * replay_bytes).div_ceil(denom);
        let repair = add.div_ceil(7);
        let audit = add.div_ceil(30);
        oracle.stored += 4 * add * 86400;
        oracle.read += 3 * add + repair + 4 * audit + add + refresh + replay;
        oracle.write += 2 * add + repair + 2 * (refresh + build);
        oracle.source += 2 * add + repair.div_ceil(2) + audit + refresh + replay;
        oracle.target += add + repair + refresh + build;
        oracle.link[0] += repair.div_ceil(2);
        oracle.ingress += repair;
        oracle.restore += repair;
        oracle.fits &= oracle.link[0] <= pb * 800 * ONE && oracle.ingress <= pb * 1800 * ONE;
        let case = Case {
            adjusted: change,
            oracle,
            memory: old.pack.memory_bps + query_memory,
            pb,
        };
        ceilings.push(limit(&case, &old.pack, row.cold, base)?);
        let miss1 = miss(&old.pack, 10_000, row.cold);
        let full = miss(&old.pack, ONE, row.cold);
        let page = query(old.pack.locator_width);
        if case.price(base).fits {
            masks[0] |= 1 << i;
        }
        if case.price(base + miss1).fits {
            masks[1] |= 1 << i;
        }
        if case.price(base + full).fits {
            masks[2] |= 1 << i;
        }
        if case.price(base + full + page).fits {
            masks[3] |= 1 << i;
        }
        if case.price(base + query(old.pack.data_width)).fits {
            masks[4] |= 1 << i;
        }
        let line_case = Case {
            memory: old.pack.memory_bps + node_memory,
            ..case
        };
        if line_case.price(base).fits {
            masks[5] |= 1 << i;
        }
        receipts.push(case);
    }
    let all_limit = if ceilings.iter().any(|c| c.is_none()) {
        None
    } else {
        ceilings.iter().flatten().copied().min()
    };
    let last = receipts[47];
    Ok(
        json!({"shape":row.shape,"layout":row.layout,"runs":r,"pb":old.pb,"slow":old.slow,
        "replace":old.replace,"churn":old.churn,"allocation":old.pack.unit,"online":online,
        "directory":{"runs":r,"groups":groups,"pages":row.pages,"prefix_pages":row.prefix_pages,
            "old_pages":row.old_pages,"old_bytes":row.old_bytes,"key_bytes":row.key_bytes,
            "control":h,"roots":roots,"resident":resident,"resident_group":resident_single,
            "feed_pages":5*r,"aux_pages":aux_pages,"aux_bytes":aux_bytes,
            "prefix_control":inv.prefix_h,"prefix_runs":inv.prefix_runs,
            "build_bytes":write_meta,"replay_bytes":replay_bytes,"line_memory":node_memory,
            "cold_control":h+pen_h,"cold_extra":cold_extra,"lookup":lookup,"query_memory":query_memory,
            "memory":old.pack.memory_bps + query_memory,"policy_refresh":refresh,
            "cold":row.cold,"work":row.work,
            "resident_gb":GB.map(|gb| resident <= gb * 1_000_000_000)},
        "ceilings":ceilings,"all_limit":all_limit,"masks":masks,"pass":masks.map(u64::count_ones),
        "measured":{"witness":row.witness,"builder":row.builder,
            "index_sha256":row.index_sha256,"pointers_sha256":row.pointers_sha256},
        "case190":last.price(base),"miss190":last.price(base + miss(&old.pack, ONE, row.cold)),
        "billing_sha256":digest_of(&receipts)?}),
    )
}
