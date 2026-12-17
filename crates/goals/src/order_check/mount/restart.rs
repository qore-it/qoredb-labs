//! Optimistic bound for an owner that tracks each bounded pack separately.
use super::*;

const MEMORY: u128 = 2_048_000_000_000;
const PAGE_BYTES: u128 = 4096;
const STAMP: u128 = 56 + 32;

fn row(i: &price::Input, pb: u128, k: u128) -> Result<Value> {
    let useful = u128::from(i.useful);
    let pages = u128::from(i.bytes) / PAGE_BYTES;
    require(
        useful > 0 && (1..=24).contains(&pages) && (1..=4).contains(&k),
        "bad archive bound",
    )?;
    let count = (pb * 1_000_000_000_000_000).div_ceil(useful);
    let pool = 4_000_000_000 * pb;
    let held = (MEMORY / (STAMP * k)).min(count);
    let per_archive = PAGE_BYTES * (1 + k * pages.div_ceil(k));
    let mut lookup = vec![];
    for payload in [4096, 472] {
        let queries = 200_000_000u128.div_ceil(payload);
        let misses = (queries * (count - held)).div_ceil(count);
        let body = per_archive - PAGE_BYTES;
        let hits = (queries * u128::from(i.pages)).div_ceil(u128::from(i.hits));
        let base = PAGE_BYTES * hits;
        let cold = misses * body;
        let left = pool.saturating_sub(base);
        let affordable = (left / body).min(queries);
        let need = (count * (queries - affordable)).div_ceil(queries);
        lookup.push(json!({
            "useful_per_hit":payload,"queries":queries,"misses":misses,"minimum_data_bps":base,
            "attestation_bps":cold,"without_routes_bps":base+cold,"fits_pool_alone":base+cold<=pool,
            "minimum_warm_archives":need,"max_stamp_bytes":MEMORY/(need*k).max(1)
        }));
    }
    Ok(json!({
        "shape":i.shape,"pb":pb,"k":k,"archives":count,"per_archive_bytes":per_archive,
        "all_roots_bytes":count*PAGE_BYTES,"minimum_hot_stamps":count*STAMP*k,
        "warm_archives":held,"full_check_bytes":count*per_archive,"full_check_seconds":(count*per_archive).div_ceil(pool),
        "lookup":lookup
    }))
}

pub(super) fn bounds(inputs: &[price::Input]) -> Result<Value> {
    let mut rows = vec![];
    for i in inputs {
        require(i.hits > 0 && i.pages >= i.hits, "missing query charges")?;
        for pb in [2, 10] {
            for k in 1..=4 {
                rows.push(row(i, pb, k)?);
            }
        }
    }
    Ok(json!({
        "memory_bytes":MEMORY,"stamp_bytes":STAMP,
        "assumptions":[
            "Sensitivity, not additional traffic in the warm placement bill. D048 archive density throughout the domain.",
            "Spend all map RAM on k stamp and root digest pairs per archive. No path, descriptor, route, degraded or query contention costs.",
            "Uniform independent hits. Every cold acquisition verifies k complete packs. Give away the root and every other obligation for point pricing.",
            "Full restart reads one root plus k packs per archive at the entire reserved pool, with no overlap or historical credit."
        ],"rows":rows
    }))
}

#[test]
fn checking_a_cold_basis_costs_all_padding_even_if_only_one_point_is_needed() {
    let i = price::Input {
        shape: order::wave::Shape::Open,
        useful: 45312,
        bytes: 73728,
        hits: 2400,
        pages: 3568,
    };
    let triple = row(&i, 2, 1).unwrap();
    let four = row(&i, 2, 4).unwrap();
    assert_eq!(triple["per_archive_bytes"], 77824);
    assert_eq!(four["per_archive_bytes"], 86016);
    assert_eq!(triple["lookup"][1]["fits_pool_alone"], false);
    assert_eq!(four["lookup"][0]["fits_pool_alone"], true);
    assert_eq!(four["warm_archives"], 2_048_000_000_000u64 / (4 * 88));
}
