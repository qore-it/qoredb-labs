//! Exhaustive small Lintel histories: layered noninitial minima and ordinals.

use super::owner::{
    B, CarryStep, D, Event, OwnerSpec, build_owner, check_carries, check_coordinates, owner_events,
};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const PREFIXES: [u32; 3] = [0x8000_0000, 0x9000_0000, 0xA000_0000];

struct CaseSpec {
    name: &'static str,
    owners: Vec<OwnerSpec>,
}

struct Layer {
    event: Event,
    participants: Vec<usize>,
    positions: Vec<u64>,
}

fn layers(case: &CaseSpec) -> Vec<Layer> {
    let all: Vec<usize> = (0..case.owners.len()).collect();
    let left: Vec<usize> = case
        .owners
        .iter()
        .enumerate()
        .filter_map(|(idx, owner)| (owner.openings >= 2).then_some(idx))
        .collect();
    let mut out = Vec::new();
    let mut next = 0u64;
    for (event, participants) in [
        (Event::SecondLeaf, all.clone()),
        (Event::OpenRight, all),
        (Event::OpenLeft, left),
    ] {
        if participants.is_empty() {
            continue;
        }
        let count = participants.len();
        let positions = (next..next + count as u64).collect();
        next += count as u64;
        out.push(Layer {
            event,
            participants,
            positions,
        });
    }
    out
}

fn event_bits(case: &CaseSpec) -> Vec<Vec<(Event, usize)>> {
    let mut next = 0usize;
    let mut out = Vec::new();
    for owner in &case.owners {
        let mut bits = Vec::new();
        for event in owner_events(owner.openings) {
            bits.push((event, next));
            next += 1;
        }
        out.push(bits);
    }
    out
}

fn permutations(items: &[usize]) -> Vec<Vec<usize>> {
    fn walk(items: &[usize], used: &mut [bool], cur: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        if cur.len() == items.len() {
            out.push(cur.clone());
            return;
        }
        for (idx, &item) in items.iter().enumerate() {
            if !used[idx] {
                used[idx] = true;
                cur.push(item);
                walk(items, used, cur, out);
                cur.pop();
                used[idx] = false;
            }
        }
    }
    let mut out = Vec::new();
    let mut used = vec![false; items.len()];
    walk(items, &mut used, &mut Vec::new(), &mut out);
    out
}

fn factorial(n: usize) -> u64 {
    (1..=n as u64).product()
}

fn ordinal_vectors(case: &CaseSpec, layers: &[Layer]) -> BTreeSet<Vec<Option<u64>>> {
    let options: Vec<Vec<Vec<usize>>> = layers
        .iter()
        .map(|layer| permutations(&layer.participants))
        .collect();
    let mut combos: Vec<Vec<Vec<usize>>> = vec![Vec::new()];
    for choices in &options {
        let mut next = Vec::new();
        for combo in &combos {
            for choice in choices {
                let mut extended = combo.clone();
                extended.push(choice.clone());
                next.push(extended);
            }
        }
        combos = next;
    }
    let owners = case.owners.len();
    let mut out = BTreeSet::new();
    for combo in combos {
        let mut vector = Vec::with_capacity(layers.len() * owners);
        for (layer, order) in layers.iter().zip(&combo) {
            assert_eq!(order.len(), layer.positions.len());
            assert_eq!(
                order.iter().copied().collect::<BTreeSet<_>>().len(),
                layer.participants.len()
            );
            for owner in 0..owners {
                match order.iter().position(|&item| item == owner) {
                    Some(at) => vector.push(Some(layer.positions[at])),
                    None => vector.push(None),
                }
            }
        }
        for owner in 0..owners {
            let mut last = None;
            for layer in 0..layers.len() {
                if let Some(position) = vector[layer * owners + owner] {
                    if let Some(previous) = last {
                        assert!(previous < position, "growth order inside owner");
                    }
                    last = Some(position);
                }
            }
        }
        assert!(out.insert(vector), "distinct ordinal vector");
    }
    out
}

fn case(spec: &CaseSpec) -> Value {
    check_coordinates();
    let layer_list = layers(spec);
    let bits = event_bits(spec);
    let issued_count: usize = bits.iter().map(Vec::len).sum();
    assert!(issued_count <= 12, "small exhaustive case");
    let cut_count = 1u64 << issued_count;
    let mut cut_set: BTreeSet<Vec<u128>> = BTreeSet::new();
    let mut carry_seen: Vec<Option<Vec<CarryStep>>> = vec![None; spec.owners.len()];
    let mut owner_constructions = 0u64;
    let mut carry_logs = 0u64;
    let mut carry_steps = 0u64;
    for mask in 0..cut_count {
        let mut cuts = Vec::new();
        for (idx, owner) in spec.owners.iter().enumerate() {
            let built = build_owner(owner, &bits[idx], mask);
            cuts.extend(built.cuts);
            let log = check_carries(&built.owner, owner, &built.issued);
            carry_logs += 1;
            carry_steps += log.len() as u64;
            match &carry_seen[idx] {
                None => carry_seen[idx] = Some(log),
                Some(previous) => assert_eq!(previous, &log, "next-week carry unaffected"),
            }
            owner_constructions += 1;
        }
        assert!(cut_set.insert(cuts), "distinct exact cut vector");
    }
    assert_eq!(cut_set.len() as u64, cut_count);
    let ord_set = ordinal_vectors(spec, &layer_list);
    let expected_ord: u64 = layer_list
        .iter()
        .map(|layer| factorial(layer.participants.len()))
        .product();
    assert_eq!(ord_set.len() as u64, expected_ord);
    let base_cut = cut_set.iter().next().expect("cut vector").clone();
    let same_cut: BTreeSet<(Vec<u128>, Vec<Option<u64>>)> = ord_set
        .iter()
        .map(|ordinal| (base_cut.clone(), ordinal.clone()))
        .collect();
    assert_eq!(same_cut.len() as u64, expected_ord);
    assert!(
        expected_ord > 1,
        "distinct outputs for identical suffix cuts"
    );

    let owner_rows: Vec<Value> = spec
        .owners
        .iter()
        .map(|owner| {
            json!({
                "scope": owner.scope,
                "prefix": format!("{:#010x}", owner.prefix),
                "openings": owner.openings
            })
        })
        .collect();
    let layer_rows: Vec<Value> = layer_list
        .iter()
        .map(|layer| {
            json!({
                "event": layer.event.name(),
                "participants": layer.participants,
                "positions": layer.positions,
                "contiguous": layer.positions.windows(2).all(|pair| pair[1] == pair[0] + 1)
            })
        })
        .collect();
    let layer_sizes: Vec<usize> = layer_list
        .iter()
        .map(|layer| layer.participants.len())
        .collect();
    json!({
        "case": spec.name,
        "b": B,
        "d": D,
        "seed_full_leaves": 2,
        "owners": owner_rows,
        "layers": layer_rows,
        "layer_sizes": layer_sizes,
        "issued_noninitial_minima": issued_count,
        "choices_per_minimum": 2,
        "cut_vectors": cut_set.len(),
        "expected_cut_vectors": cut_count,
        "ordinal_vectors": ord_set.len(),
        "expected_ordinal_vectors": expected_ord,
        "combined_cut_ordinal_pairs": cut_count * expected_ord,
        "same_cuts_distinct_ordinals": same_cut.len(),
        "growth_order_preserved": true,
        "issued_minima_remain_minimum": true,
        "next_week_carry_unaffected": true,
        "owner_constructions": owner_constructions,
        "carry_logs_checked": carry_logs,
        "carry_steps_checked": carry_steps,
        "all_checks": true
    })
}

fn owner(scope: u32, prefix: u32, openings: usize) -> OwnerSpec {
    OwnerSpec {
        scope,
        prefix,
        openings,
    }
}

pub fn report() -> Value {
    let cases = [
        CaseSpec {
            name: "equal_pair",
            owners: vec![owner(0, PREFIXES[0], 2), owner(0, PREFIXES[1], 2)],
        },
        CaseSpec {
            name: "scope_triple",
            owners: vec![
                owner(0, PREFIXES[0], 2),
                owner(0, PREFIXES[1], 2),
                owner(1, PREFIXES[2], 2),
            ],
        },
        CaseSpec {
            name: "unequal_layers_scopes",
            owners: vec![
                owner(0, PREFIXES[0], 2),
                owner(1, PREFIXES[1], 2),
                owner(1, PREFIXES[2], 1),
            ],
        },
    ];
    let rows: Vec<Value> = cases.iter().map(case).collect();
    let sum = |key: &str| -> u64 {
        rows.iter()
            .map(|row| row[key].as_u64().expect("count"))
            .sum()
    };
    json!({
        "case_count": rows.len(),
        "cases": rows,
        "totals": {
            "cut_vectors": sum("cut_vectors"),
            "ordinal_vectors": sum("ordinal_vectors"),
            "combined_cut_ordinal_pairs": sum("combined_cut_ordinal_pairs"),
            "owner_constructions": sum("owner_constructions"),
            "carry_logs_checked": sum("carry_logs_checked"),
            "carry_steps_checked": sum("carry_steps_checked")
        },
        "all_checks": true
    })
}
