//! Finite lower-bound experiment: a fresh common grant before late choice of one owner.
use qoredb_goals::{canonical::sha256_hex, synthesis::synthesize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const PROTOCOL: &[u8] = include_bytes!("../../../docs/research/selective-delivery-protocol.md");

fn vectors(p: usize, h: usize, k: usize) -> Vec<Vec<usize>> {
    (0..(h + 1).pow(p as u32))
        .map(|code| decode(code, p, h))
        .filter(|x| x.iter().filter(|&&v| v != 0).count() <= k)
        .collect()
}

fn binom(n: usize, k: usize) -> u128 {
    let k = k.min(n - k);
    (1..=k).fold(1u128, |r, i| r * (n - k + i) as u128 / i as u128)
}

fn capped(p: usize, h: usize, k: usize) -> u128 {
    (0..=k.min(p))
        .map(|j| binom(p, j) * (0..j).fold(1u128, |r, _| r * h as u128))
        .sum()
}

// Lexicographic rank: count all shorter choices at the next
// coordinate, subject to the remaining nonzero allowance.
fn rank(x: &[usize], h: usize, mut k: usize) -> u128 {
    let mut code = 0;
    for (i, &v) in x.iter().enumerate() {
        if v > 0 {
            let rest = x.len() - 1 - i;
            code += capped(rest, h, k);
            k -= 1;
            code += (v - 1) as u128 * capped(rest, h, k);
        }
    }
    code
}

fn tail(mut code: u128, p: usize, h: usize, mut k: usize, owner: usize) -> Option<usize> {
    if owner >= p || code >= capped(p, h, k) {
        return None;
    }
    for i in 0..=owner {
        let rest = p - 1 - i;
        let zero = capped(rest, h, k);
        let value = if code < zero {
            0
        } else {
            k -= 1;
            code -= zero;
            let block = capped(rest, h, k);
            let v = 1 + (code / block) as usize;
            code %= block;
            v
        };
        if i == owner {
            return Some(value);
        }
    }
    None
}

fn encode(x: &[usize], h: usize) -> usize {
    x.iter().fold(0usize, |a, &v| a * (h + 1) + v)
}

fn decode(mut c: usize, p: usize, h: usize) -> Vec<usize> {
    let mut x = vec![0; p];
    for slot in (0..p).rev() {
        x[slot] = c % (h + 1);
        c /= h + 1;
    }
    x
}

fn witness(x: &[usize], z: &[usize]) -> (usize, usize, bool, bool) {
    let i = (0..x.len()).find(|&i| x[i] != z[i]).expect("distinct");
    let y = x[i].min(z[i]);
    assert_ne!(y == x[i], y == z[i]);
    (i, y, y == x[i], y == z[i])
}

fn dirty_mask(x: &[usize]) -> usize {
    (0..x.len())
        .filter(|&i| x[i] > 0)
        .fold(0, |m, i| m | 1 << i)
}

fn dirty_answer(mask: usize, i: usize, y: usize, h: usize) -> Option<bool> {
    match ((mask >> i) & 1, y) {
        (0, _) => Some(y == 0),
        (_, 0) => Some(false),
        (_, y) if y == h => Some(true),
        _ => None,
    }
}

struct Big(Vec<u32>);

impl Big {
    fn mul(&mut self, m: u32) {
        let mut c = 0u64;
        for x in &mut self.0 {
            let v = u64::from(*x) * u64::from(m) + c;
            *x = v as u32;
            c = v >> 32;
        }
        if c > 0 {
            self.0.push(c as u32);
        }
    }
    fn bits(&self) -> u32 {
        self.0.len() as u32 * 32 - self.0.last().unwrap().leading_zeros()
    }
    fn pow_two(&self) -> bool {
        let mut it = self.0.iter().rev();
        it.next().unwrap().is_power_of_two() && it.all(|&x| x == 0)
    }
}

fn ceil_log2(n: u128) -> u32 {
    if n <= 1 {
        0
    } else {
        128 - n.leading_zeros() - if n.is_power_of_two() { 1 } else { 0 }
    }
}

fn synthesis_aux() -> Value {
    let mut worlds = vec![];
    let mut readings = vec![];
    let mut id = 0usize;
    for x in vectors(2, 2, 2) {
        let mask = dirty_mask(&x) as u32;
        for i in 0..2 {
            for y in 0..=x[i] {
                let name = format!("w{id}");
                let req = if y == x[i] { 1 } else { 0 };
                worlds.push(json!({"id":name,"context":format!("i{i}y{y}"),"required":req}));
                readings.push(json!({"id":name,"values":[encode(&x, 2) as u32, mask, null]}));
                id += 1;
            }
        }
    }
    let target = json!({
        "schema":"qoredb-goals/target/v1",
        "task":{"task":"delivery-codes","failure_family":"late-owner-choice"},
        "loss_budget":0,"worlds":worlds
    });
    let tb = serde_json::to_vec(&target).unwrap();
    let inventory = json!({
        "schema":"qoredb-goals/channels/v1","target_sha256":sha256_hex(&tb),
        "channels":["common_code","dirty_mask","wildcard"],
        "controls":[{"name":"dirty_only","channels":["dirty_mask"]},
            {"name":"wildcard_only","channels":["wildcard"]}],
        "readings":readings
    });
    let rep = synthesize(&tb, &serde_json::to_vec(&inventory).unwrap()).unwrap();
    assert_eq!(rep.minimal_sets, vec![vec!["common_code".to_string()]]);
    assert!(rep.controls[0].counterexample.is_some() && rep.controls[1].counterexample.is_some());
    json!({
        "P":2,"H":2,"worlds":rep.worlds,
        "pairs_requiring_separation":rep.pairs_requiring_separation,
        "minimal_sets":rep.minimal_sets,"dirty_counterexample":rep.controls[0].counterexample,
        "wildcard_counterexample":rep.controls[1].counterexample
    })
}

#[test]
fn synthetic_delivery_codes_lower_bound() {
    let (p, mut pairs_checked) = (4usize, 0u64);
    let mut enumeration = vec![];
    for h in [1usize, 2, 4] {
        let full = (h + 1).pow(p as u32);
        assert_eq!(vectors(p, h, p).len(), full);
        for k in 0..=p {
            let sel = vectors(p, h, k);
            assert_eq!(sel.len() as u128, capped(p, h, k));
            let msgs: BTreeSet<usize> = sel.iter().map(|x| encode(x, h)).collect();
            assert_eq!(msgs.len(), sel.len());
            let mut pairs = 0u64;
            for (a, x) in sel.iter().enumerate() {
                for z in &sel[a + 1..] {
                    let (i, y, ox, oz) = witness(x, z);
                    assert!(y <= x[i] && y <= z[i] && ox != oz);
                    pairs += 1;
                }
            }
            assert_eq!(pairs, (sel.len() * (sel.len() - 1) / 2) as u64);
            pairs_checked += pairs;
            enumeration.push(json!({"P":p,"H":h,"K":k,"required":sel.len(),"full":full,
                "messages_distinct":msgs.len(),"pairs_checked":pairs}));
        }
    }

    let (mut codec_cases, mut smaller_cases) = (0u64, 0u64);
    for h in [1usize, 2, 4] {
        for k in 0..=p {
            let sel = vectors(p, h, k);
            for (msg, x) in sel.iter().enumerate() {
                let encoded = rank(x, h, k);
                assert_eq!(encoded, msg as u128);
                for (i, &expected) in x.iter().enumerate() {
                    let observed = tail(encoded, p, h, k, i).unwrap();
                    for y in 0..=expected {
                        assert_eq!(y == observed, y == expected);
                        codec_cases += 1;
                    }
                }
            }
            if k == p {
                for x in &sel {
                    let msg = encode(x, h);
                    let dec = decode(msg, p, h);
                    assert_eq!(dec, *x);
                    for i in 0..p {
                        for y in 0..=x[i] {
                            assert_eq!(y == dec[i], y == x[i]);
                        }
                    }
                }
            }
            if sel.len() > 1 {
                let (a, b, n) = (sel.len() - 1, 0, sel.len() - 1);
                let (i, y, oa, ob) = witness(&sel[a], &sel[b]);
                assert!(y <= sel[a][i] && y <= sel[b][i] && oa != ob && a % n == b % n);
                smaller_cases += 1;
            } else {
                assert_eq!(sel.len(), 1);
            }
        }
    }

    let mut dirty_h1_cases = 0u64;
    for x in vectors(p, 1, p) {
        let mask = dirty_mask(&x);
        for (i, &v) in x.iter().enumerate() {
            for y in 0..=v {
                assert_eq!(dirty_answer(mask, i, y, 1), Some(y == v));
                dirty_h1_cases += 1;
            }
        }
    }
    let delayed = |h: usize| {
        let (a, b) = (vec![1usize, 0, 0, 0], vec![2usize, 0, 0, 0]);
        assert_eq!(dirty_mask(&a), dirty_mask(&b));
        assert_eq!(dirty_answer(dirty_mask(&a), 0, 1, h), None);
        json!({"H":h,"x_complete":a,"x_incomplete":b,"same_dirty_mask":dirty_mask(&a),
            "local_delivered":1,"return_receipt_delayed":true})
    };
    let (h2, h4) = (delayed(2), delayed(4));

    let xs = vectors(p, 2, p);
    let mut outcomes: BTreeMap<(usize, usize, usize), BTreeSet<bool>> = BTreeMap::new();
    for x in &xs {
        let mask = dirty_mask(x);
        for (i, &v) in x.iter().enumerate() {
            for y in 0..=v {
                outcomes.entry((mask, i, y)).or_default().insert(y == v);
            }
        }
    }
    let ambiguous_keys = outcomes.values().filter(|o| o.len() == 2).count() as u64;
    for (&(m, i, y), o) in &outcomes {
        assert_eq!(dirty_answer(m, i, y, 2).is_none(), o.len() == 2);
    }
    let mut ambiguous_obs = 0u64;
    for x in &xs {
        let m = dirty_mask(x);
        for (i, &v) in x.iter().enumerate() {
            for y in 0..=v {
                ambiguous_obs += (outcomes[&(m, i, y)].len() == 2) as u64;
            }
        }
    }
    assert_eq!((ambiguous_keys, ambiguous_obs), (32, 216));

    let (bp, bh) = (256usize, 8usize);
    let (b1, b8) = (capped(bp, bh, 1), capped(bp, bh, 8));
    assert_eq!((b1, b8), (2049, 6_900_715_676_167_660_759_041));
    assert!(b1 > (1u128 << 11) && b8 > (1u128 << 72) && b8 <= (1u128 << 73));
    assert_eq!((ceil_log2(b1), ceil_log2(b8)), (12, 73));
    let mut big = Big(vec![1]);
    for _ in 0..bp {
        big.mul(bh as u32 + 1);
    }
    let bits_all = big.bits();
    assert!(bits_all == 812 && !big.pow_two());

    let synthetic = json!({
        "schema":"qoredb-goals/delivery-codes/v1","protocol_sha256":sha256_hex(PROTOCOL),
        "synthetic":true,"qualification_evidence":false,"promotion":false,"deployment_authorized":false,
        "model":{"clean_base":true,"later_slots":"H","owner_i":"touched in first x_i slots, x_i in 0..=H",
            "local":"y_i in 0..=x_i applied in order; complete iff y_i == x_i",
            "grant":"one message before late owner choice, no fallback"},
        "uncapped":{"required_messages":"(H+1)^P","witness":"any differing i, y=min(x_i,x'_i)"},
        "pairs_across_all_P4_caps":pairs_checked,
        "cap":{"formula":"sum_{k=0}^{min(K,P)} C(P,k) H^k","meaning":"at most K nonzero tails"},
        "enumeration":enumeration,
        "exact_codec":{"encoding":"capped tuple rank","decoder_inputs":"rank, P, H, K, owner and delivered prefix",
            "cases_checked":codec_cases,"smaller_alphabet_collisions":smaller_cases},
        "dirty_mask":{"P":p,"H1_cases":dirty_h1_cases,"H_ge_2_delayed_receipt":[h2,h4],
            "H2_ambiguous_keys":ambiguous_keys,"H2_observations_needing_fallback":ambiguous_obs},
        "minimum_fixed_bits":{"P":bp,"H":bh,
            "K1":{"required_messages":b1.to_string(),"ceil_bits":ceil_log2(b1)},
            "K8":{"required_messages":b8.to_string(),"ceil_bits":ceil_log2(b8)},
            "Kall":{"required_messages":"9^256","ceil_bits":bits_all,"bound":"2^811 < 9^256 < 2^812"}},
        "synthesis_aux":synthesis_aux(),
        "hardware_timing":false,
        "limits":"Known clean base and trusted monotone prefixes. Not a bound on a directory lookup or a routed marker."
    });
    println!("\nQOREDB_DELIVERY_CODES {synthetic}");
}

#[test]
fn negative_controls_reject_insufficient_codes() {
    let (p, h) = (4usize, 4usize);
    let (x, a, b) = (vec![2, 0, 0, 0], vec![1, 0, 0, 0], vec![2, 0, 0, 0]);
    let msg = encode(&x, h);
    assert_eq!(decode(msg, p, h), x);
    assert_ne!(0, decode(msg, p, h)[0]);
    assert_eq!(tail(capped(p, h, 2), p, h, 2, 0), None);
    assert_eq!(tail(0, p, h, 2, p), None);
    let (i, y, oa, ob) = witness(&a, &b);
    assert!(y <= a[i] && y <= b[i] && oa != ob && dirty_mask(&a) == dirty_mask(&b));
    assert_eq!(dirty_answer(dirty_mask(&a), 0, 1, 2), None);
    assert_eq!(capped(p, h, 0), 1);
    assert_eq!(ceil_log2(2049), 12);
}
