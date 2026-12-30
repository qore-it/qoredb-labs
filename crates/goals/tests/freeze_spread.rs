//! A single target- and pin-independent message, even chosen with hindsight.
use qoredb_goals::{
    canonical::sha256_hex,
    synthesis::freeze::{COMMON, HOT, minimum},
};
use serde_json::json;

const PLAN: &[u8] = include_bytes!("../../../docs/research/freeze-spread-protocol.md");
const N: u128 = 1 << 16;
const TURNS: u128 = 255;
const K: u128 = TURNS * 40;
const BITS: u128 = (HOT * 8 + 256) as u128;
const SPLIT: u128 = 15360;

// log2 of a lower bound on the total worlds / worlds per message,
// rounded down conservatively. This is not an exact covering number.
fn gap(copies: u128) -> (u128, u128) {
    // C(N,K)/C(m,K) >= (N/m)^K. For small m this alone suffices.
    let small = N / 1024;
    assert_eq!(N, small * 1024);
    let denom = SPLIT / 1024;
    assert_eq!(SPLIT, denom * 1024);
    assert!(small.pow(12) > (1 << 25) * denom.pow(12));
    assert_eq!(K % 12, 0);
    let support_only = K / 12 * 25;

    // For m>SPLIT at least m-K bases represent never-changed keys.
    let largest = K + copies;
    assert!(largest > SPLIT && N * N > 8 * largest * largest);
    assert_eq!(K % 2, 0);
    let support = 3 * (K / 2);
    let remaining = copies - (SPLIT + 1 - K);
    // Balanced allocations maximize the multinomial coefficient.
    // At most (K+1)^TURNS different count vectors sum to K.
    const { assert!(TURNS.pow(8) > 1 << 63 && K + 1 < 1 << 14) };
    assert_eq!(K % 8, 0);
    let balanced = K / 8 * 63 - TURNS * 14;
    // Choose a mismatch set, then give each mismatch a whole byte.
    let covered = K + 8 * remaining;
    (support_only, support + balanced.saturating_sub(covered))
}

fn small() -> usize {
    // 6 targets, two turns with two changes each; 3 is never.
    let all: Vec<[u8; 6]> = (0..3usize.pow(6))
        .map(|mut code| {
            std::array::from_fn(|_| {
                let d = (code % 3 + 1) as u8;
                code /= 3;
                d
            })
        })
        .collect();
    let worlds: Vec<_> = all
        .iter()
        .filter(|xs| (1..=3).all(|t| xs.iter().filter(|&&v| v == t).count() == 2))
        .collect();
    assert_eq!(worlds.len(), 90);
    let mut cases = 0;
    for g in &all {
        let m = g.iter().filter(|&&t| t <= 2).count();
        for copies in 0..=6 {
            let mut covered = 0;
            for &f in &worlds {
                let mut needed = 0;
                let mut valid = true;
                for (&switch, &first) in g.iter().zip(f) {
                    for cut in 1..=2 {
                        if cut >= first && cut < switch {
                            valid = false;
                        }
                    }
                    needed += usize::from((1..=2).any(|cut| cut >= switch && cut < first));
                }
                if valid && needed <= copies {
                    covered += 1;
                }
                cases += 1;
            }
            if m < 4 || m > 4 + copies {
                assert_eq!(covered, 0);
                continue;
            }
            let supports = m * (m - 1) * (m - 2) * (m - 3) / 24;
            let p = copies - (m - 4);
            // At most sum_{j<=p} C(4,j)*1^j assignments per support.
            let assignments = [1, 5, 11, 15, 16][p.min(4)];
            assert!(covered <= supports * assignments.min(6));
        }
    }
    cases
}

#[test]
fn layout_hints_do_not_buy_arbitrary_spread() {
    let mut sequential = vec![0u8; N as usize];
    let mut reversed = sequential.clone();
    for id in 0..K as u16 {
        let t = (id / 40 + 1) as u8;
        sequential[usize::from(id)] = t;
        reversed[usize::from(id.reverse_bits())] = t;
    }
    let cost = |f: &[u8]| {
        minimum(f, 32, HOT - COMMON - 1)
            .unwrap()
            .seeds(f)
            .unwrap()
            .len()
    };
    let ordered = cost(&sequential);
    let spread = cost(&reversed);
    for i in 0..N as u32 {
        assert_eq!(
            sequential[i as usize],
            reversed[(i as u16).reverse_bits() as usize]
        );
    }
    assert!(ordered <= K as usize && spread > K as usize);
    let copies = 12800;
    let (a, b) = gap(copies);
    let (next_a, next_b) = gap(copies + 1);
    assert_eq!((a, b), (21250, 20743));
    assert!(a.min(b) > BITS && next_a.min(next_b) <= BITS);
    let cases = small();
    println!(
        "\nQOREDB_FREEZE_SPREAD {}",
        json!({
            "schema":"qoredb-goals/freeze-spread/v1","protocol_sha256":sha256_hex(PLAN),
            "synthetic":true,"qualification_evidence":false,"promotion":false,
            "deployment_authorized":false,"hardware_timing":false,
            "small_cases":cases,"targets":N,"turns":TURNS,"distinct_edits":K,
            "grant_bits":BITS,"copy_budget":K,"insufficient_even_with":copies,
            "split":SPLIT,"small_support_bits":a,"large_support_bits":b,
            "adjacent_bound_only":next_a.min(next_b),"no_achievability_claim":true,
            "width_32_offline":{"layout_bytes":1,"ordered":ordered,
                "bit_reversed":spread,"after_known_inverse":ordered}
        })
    );
}
