//! Minimize over a continuous family of balanced designs. All rates
//! use a common exact denominator, not a floating-point grid.
use qoredb_goals::canonical::sha256_hex;
use serde_json::json;

const PROTOCOL: &[u8] = include_bytes!("../../../docs/research/triad-floor-protocol.md");
const DAY: u128 = 86400;
const SHARE: u128 = 120;
const DEN: u128 = SHARE * 30 * 7 * DAY;
const INGEST: u128 = 100_000_000;

fn corner(pb: u128, k: u128, a: u128) -> (u128, u128) {
    let data = pb * 1_000_000_000_000_000;
    let meta = data / 1_000_000 * (209 * 128 + 109 * 32);
    let cold = data - DAY * INGEST;
    let home = data - cold + meta;
    let growth = INGEST + 100 * 30240;
    let movement = (data + meta).div_ceil(86_400_000);
    let live = 200_000_000 + 6400 * 209 + 10 * growth + movement * 2 + 200 * 250 * 200;
    assert_eq!(k * (SHARE - a) % (k - 1), 0);
    let repair = a.max(k * (SHARE - a) / (k - 1));
    let steady = (live + INGEST) * DEN + 4 * a * INGEST * (DEN / SHARE);
    let audit = 4 * (home * SHARE + a * cold) * 7;
    let rebuild = (2 * SHARE * home + (a + repair) * cold) * 30;
    let readback = (SHARE * home + a * cold) * 30;
    (steady + audit + rebuild, readback)
}

#[test]
fn free_code_choice_still_pays_for_verified_writes() {
    let mut cases = vec![];
    for pb in [2, 10] {
        for k in [2, 3] {
            for minimum in [60, 70] {
                // The maximum of two linear repair costs changes
                // slope only at a=k/(2k-1). Keep both endpoints too.
                let split = k * SHARE / (2 * k - 1);
                assert_eq!(split * (2 * k - 1), SHARE * k);
                let corners = [minimum, split, SHARE];
                let cap = pb * 4_000_000_000 * DEN;
                let rates = corners.map(|a| corner(pb, k, a));
                let bare = rates.iter().map(|r| r.0).min().unwrap();
                let checked = rates.iter().map(|r| r.0 + r.1).min().unwrap();
                let minimum_bps = checked.div_ceil(DEN);
                assert!((minimum_bps - 1) * DEN < checked && checked <= minimum_bps * DEN);
                assert!(checked > cap);
                if pb == 2 && k == 2 {
                    assert!(bare > cap);
                }
                // A ratio of affine functions with positive denominator
                // is monotone or constant within each piece.
                let allowed = rates
                    .iter()
                    .filter(|r| r.0 <= cap)
                    .map(|r| (cap - r.0) * 1_000_000 / r.1)
                    .max();
                if let Some(ppm) = allowed {
                    let fits = |x| {
                        rates
                            .iter()
                            .any(|r| r.0 * 1_000_000 + r.1 * x <= cap * 1_000_000)
                    };
                    assert!(fits(ppm) && !fits(ppm + 1));
                }
                cases.push(json!({"pb":pb,"helpers":k,"direct_required":minimum==70,
                    "a_units_of_120":corners,"cap_bps":cap/DEN,"min_no_readback_bps":bare.div_ceil(DEN),
                    "min_with_readback_bps":minimum_bps,"max_readback_ppm":allowed}));
            }
        }
    }
    println!(
        "\nQOREDB_TRIAD_FLOOR {}",
        json!({
            "schema":"qoredb-goals/triad-floor/v1","protocol_sha256":sha256_hex(PROTOCOL),
            "synthetic":true,"hardware_timing":false,"promotion":false,
            "deployment_authorized":false,"qualification_evidence":false,"cases":cases
        })
    );
}
