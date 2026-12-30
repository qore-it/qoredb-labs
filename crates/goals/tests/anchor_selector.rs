//! Information for the address of a complete holder, not for computing a value.
use qoredb_goals::canonical::sha256_hex;
use serde_json::json;

const PLAN: &[u8] = include_bytes!("../../../docs/research/anchor-selector-protocol.md");
const PAIRS: [u8; 3] = [3, 5, 6];
const KEYS: usize = 6;
const HOT: usize = 2560 * 8;

fn decode(mut code: usize, radix: usize) -> [usize; KEYS] {
    std::array::from_fn(|_| {
        let value = code % radix;
        code /= radix;
        value
    })
}

fn encode(digits: [usize; KEYS], radix: usize) -> usize {
    digits.iter().rev().fold(0, |n, &d| n * radix + d)
}

fn destination(pair: u8, lost: u8) -> u8 {
    let choices = pair & !lost;
    assert_ne!(choices, 0);
    1 << choices.trailing_zeros()
}

// Every target gets a full new page once. Two unrelated proposals
// make the participation ranks identical across all placements.
fn schedule(pairs: [usize; KEYS]) -> ([usize; 3], [u8; KEYS]) {
    let mut ranks = [0; 3];
    let mut locations = [0; KEYS];
    let mut install = |pair: u8| {
        for (i, r) in ranks.iter_mut().enumerate() {
            *r += usize::from(pair & (1 << i) != 0);
        }
    };
    for (key, &p) in pairs.iter().enumerate() {
        locations[key] = PAIRS[p];
        for step in 0..3 {
            install(PAIRS[(p + step) % 3]);
        }
    }
    install(PAIRS[0]);
    (ranks, locations)
}

fn one_rotation(bits: [usize; KEYS]) -> ([usize; 3], [u8; KEYS]) {
    let mut ranks = [0; 3];
    let mut target = [0; KEYS];
    for (epoch, pair) in [3, 6].into_iter().enumerate() {
        for (key, chosen) in bits.iter().enumerate() {
            for (i, r) in ranks.iter_mut().enumerate() {
                *r += usize::from(pair & (1 << i) != 0);
            }
            if *chosen == epoch {
                target[key] = pair;
            }
        }
    }
    (ranks, target)
}

fn incompatible(words: &[[u8; KEYS]], fixed_loss: Option<u8>) -> usize {
    let mut witnessed = 0;
    for (i, x) in words.iter().enumerate() {
        for y in &words[i + 1..] {
            let key = (0..KEYS).find(|&k| x[k] != y[k]).unwrap();
            let lost = fixed_loss.unwrap_or(x[key] & y[key]);
            assert_eq!(lost.count_ones(), 1);
            let to = destination(x[key], lost);
            assert_eq!(to & y[key], 0);
            assert_ne!(to, destination(y[key], lost));
            witnessed += 1;
        }
    }
    assert_eq!(witnessed, words.len() * (words.len() - 1) / 2);
    witnessed
}

// Exact binary lengths of 3^n. No rounding near a power of two.
fn bits(max: usize) -> Vec<usize> {
    let mut limbs = vec![1u64];
    let mut widths = vec![0];
    for _ in 0..max {
        let mut carry = 0u128;
        for limb in &mut limbs {
            let product = u128::from(*limb) * 3 + carry;
            *limb = product as u64;
            carry = product >> 64;
        }
        if carry != 0 {
            limbs.push(carry as u64);
        }
        // 3^n is odd and greater than one.
        widths.push(limbs.len() * 64 - limbs.last().unwrap().leading_zeros() as usize);
    }
    widths
}

#[test]
fn a_frontier_does_not_identify_a_holder() {
    let mut words = Vec::new();
    for code in 0..3usize.pow(KEYS as u32) {
        let digits = decode(code, 3);
        let (ranks, owners) = schedule(digits);
        assert_eq!(ranks, [13, 13, 12]);
        let grant = encode(digits, 3);
        for lost in [1, 2, 4] {
            for (key, holders) in owners.iter().enumerate() {
                let chosen = destination(PAIRS[decode(grant, 3)[key]], lost);
                assert_ne!(chosen & holders, 0);
                assert_eq!(chosen & lost, 0);
            }
        }
        words.push(owners);
    }
    let pre = incompatible(&words, None);
    let mut two = Vec::new();
    for code in 0..1 << KEYS {
        let bits = decode(code, 2);
        let (ranks, owners) = one_rotation(bits);
        assert_eq!(ranks, [6, 12, 6]);
        let grant = encode(bits, 2);
        for (key, holders) in owners.iter().enumerate() {
            let destination = [1, 4][decode(grant, 2)[key]];
            assert_ne!(destination & holders, 0);
        }
        two.push(owners);
    }
    let post = incompatible(&two, Some(2));
    // With stable AB ownership every target has the same answer.
    for lost in [1, 2, 4] {
        assert_ne!(destination(3, lost) & 3, 0);
    }
    let widths = bits(65_536);
    let ceilings = [HOT, HOT + 256].map(|budget| {
        let n = widths.partition_point(|&n| n <= budget) - 1;
        assert!(widths[n] <= budget && widths[n + 1] > budget);
        json!({"bits":budget,"before_loss_max":n,"fits_bits":widths[n],
            "next_bits":widths[n+1],"after_loss_max":budget})
    });
    assert_eq!(widths[6], 10);
    assert!(widths[256] < HOT && 65536 > HOT + 256 && widths[65536] > HOT + 256);
    println!(
        "\nQOREDB_ANCHOR_SELECTOR {}",
        json!({
            "schema":"qoredb-goals/anchor-selector/v1","protocol_sha256":sha256_hex(PLAN),
            "synthetic":true,"qualification_evidence":false,"promotion":false,
            "deployment_authorized":false,"hardware_timing":false,"keys":KEYS,
            "before_loss":{"histories":words.len(),"incompatible_pairs":pre},
            "after_loss":{"histories":two.len(),"incompatible_pairs":post},
            "ceilings":ceilings,"before_loss_bits_256":widths[256],
            "before_loss_bits_65536":widths[65536],"stable_pair_per_target_bits":0
        })
    );
}
