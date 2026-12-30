//! One old input and checked output budget per regional publication.
use serde_json::{Value, json};

pub const DAY: u128 = 15_560_640_000;
pub const WEEK: u128 = 7 * DAY;
pub const CACHE: u128 = 2_048_000_000_000 / 512;
pub const PPM: u128 = 1_000_000;
const MAX_REGION: u128 = 255;
const OUTPUT: u128 = 4;

// d=1 can target arbitrary region sizes. With d=2 allow any pair;
// removing the largest candidate must still leave enough old work.
pub fn residual(pages: u128, d: u128, ppm: u128) -> u128 {
    assert!((1..=2).contains(&d) && ppm <= PPM);
    after_excluding(pages, (d - 1) * MAX_REGION, ppm)
}

fn after_excluding(pages: u128, largest_excluded: u128, ppm: u128) -> u128 {
    let surviving = pages.saturating_sub(largest_excluded);
    (surviving * ppm).div_ceil(PPM).saturating_sub(CACHE)
}

// Outstanding tickets are cancelled on the first touched region,
// including those on still-pending names. Give away first probes.
pub fn causal(pages: u128, d: u128, ppm: u128) -> u128 {
    let r = residual(pages, d, ppm);
    let tickets = d * DAY;
    let released = WEEK - DAY;
    assert_eq!(released % tickets, 0);
    if r > (OUTPUT + 1) * tickets {
        // With integer missing pages x and k tickets, a losing
        // region for price 5 satisfies x+4 < 5(k+1), hence x<=5k.
        (OUTPUT + 1) * released
    } else {
        r.min(OUTPUT * tickets) * (released / tickets)
    }
}

// Fixed, non-feedback input. Each selected region permits at least
// ceil(p_i / price) fresh IDs in one interval for price <= OUTPUT+1.
fn intervals(pages: u128) -> Value {
    let mut results = Vec::new();
    for m in 1..=7 {
        assert_eq!(WEEK % m, 0);
        let n = WEEK / m;
        let price = (pages / n).min(OUTPUT + 1);
        let cost = m * (price * (n - DAY)).saturating_sub(CACHE);
        results.push(json!({"intervals":m,"per_interval":n,"price":price,"floor":cost}));
    }
    Value::Array(results)
}

// A second fixed trace uses artificial time in [0,1] only to count
// waiting. One region gets at most ceil(T*p_i/P) equally spaced IDs.
pub fn simple(pages: u128) -> u128 {
    // Integer number of sector equivalents: round the credit DOWN.
    let cost = OUTPUT * (WEEK - DAY);
    let credit = WEEK * (OUTPUT * OUTPUT / 2 * DAY + OUTPUT * CACHE);
    cost.saturating_sub(credit / pages)
}

// Pay one extra unit for singleton groups unless their entire old
// input stayed cached. Charge such deficits to adjacent groups.
pub fn offline(pages: u128) -> u128 {
    assert!(pages >= WEEK);
    let credit = WEEK * (25 * DAY + 14 * CACHE) / (2 * pages);
    let five = (5 * (WEEK - DAY)).saturating_sub(credit + CACHE);
    five.max(simple(pages))
}

fn namespace(n: u128, d: u128) -> u32 {
    // At most n nonempty old regions. Give every subset its own
    // whole week's fresh names, disjoint from the old names.
    let subsets = if d == 1 { n } else { n * (n - 1) / 2 };
    let bound = subsets.checked_mul(WEEK).unwrap().checked_add(n).unwrap();
    assert!(bound < u128::MAX);
    bound.ilog2() + 1
}

pub fn report(n: u128) -> Value {
    let pages = n.div_ceil(21);
    let variants = [1, 2].map(|d| {
        let samples = [0, 125_000, 250_000, 500_000, 750_000, PPM].map(
            |ppm| json!({"ppm":ppm,"residual":residual(pages,d,ppm),"sectors":causal(pages,d,ppm)}),
        );
        assert_eq!(causal(pages, d, PPM), 5 * (WEEK - DAY));
        let cut = 5 * d * DAY + CACHE + (d - 1) * MAX_REGION;
        assert_eq!(causal(cut, d, PPM), 4 * (WEEK - DAY));
        assert_eq!(causal(cut + 1, d, PPM), 5 * (WEEK - DAY));
        json!({"choices":d,"public_namespace_bits":namespace(n,d),
            "first_page_count_for_five":cut+1,"samples":samples})
    });
    let fixed = offline(pages);
    let grid = intervals(pages);
    // When offers are pairs, a single dominant owner can instead
    // absorb most old pages without ever accepting new traffic.
    let largest = pages - CACHE - 10 * DAY - 1;
    assert!(after_excluding(pages, largest, PPM) > 10 * DAY);
    assert_eq!(after_excluding(pages, largest + 1, PPM), 10 * DAY);
    assert_eq!(after_excluding(pages, pages - 1, PPM), 0);
    json!({"old_names":n, "old_sector_floor":pages,"max_old_sectors_when_paired":MAX_REGION,
        "largest_owner_for_paired_five":largest,"unbounded_pair_residual_example":0,
        "causal":variants, "offline_intervals":grid, "offline_spaced_sectors":fixed,
        "offline_four_sectors":simple(pages),
        "cache_sectors":CACHE,"checked_output_sector_floor":OUTPUT})
}
