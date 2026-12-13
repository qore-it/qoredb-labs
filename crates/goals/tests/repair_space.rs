use qoredb_goals::{TaskKey, canonical::sha256_hex, repair_space::*};
use std::{collections::BTreeSet, fs, process::Command};

fn plan(rows: [Vec<Vec<u8>>; 4]) -> Plan {
    Plan {
        schema: "qoredb-goals/repair-space/v1".into(),
        task: TaskKey::new("pilot", "loss"),
        rows,
    }
}

fn binary(v: u8) -> Vec<u8> {
    (0..3).map(|i| (v >> i) & 1).collect()
}

fn xor_span(rows: &[[u8; 2]; 4], masks: [u8; 4]) -> BTreeSet<u8> {
    let mut sums = BTreeSet::from([0]);
    for (zone, &mask) in masks.iter().enumerate() {
        for (i, &word) in rows[zone].iter().enumerate() {
            if mask & (1 << i) != 0 {
                for prior in sums.clone() {
                    sums.insert(prior ^ word);
                }
            }
        }
    }
    sums
}

#[test]
fn brute_force_xor_combinations_match_rank_access_and_all_undominated_costs() {
    let mut state = 11_u32;
    for _ in 0..48 {
        let rows: [[u8; 2]; 4] = std::array::from_fn(|_| {
            std::array::from_fn(|_| {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                (state % 7 + 1) as u8
            })
        });
        let p = plan(rows.map(|r| r.map(binary).to_vec()));
        let bytes = serde_json::to_vec(&p).unwrap();
        let r = search(&bytes).unwrap();
        assert_eq!(r.plan_sha256, sha256_hex(&bytes));
        assert!(!r.qualification_evidence);
        let all: Vec<_> = (0u8..=255)
            .map(|s| {
                let masks = std::array::from_fn(|z| (s >> (z * 2)) & 3);
                (masks, xor_span(&rows, masks))
            })
            .collect();
        for a in &r.access {
            let cap = std::array::from_fn(|i| if a.available & (1 << i) != 0 { 3 } else { 0 });
            assert_eq!(xor_span(&rows, cap).len(), 1 << a.rank);
            assert_eq!(a.data_reads.len(), 3);
            for (i, &read) in a.data_reads.iter().enumerate() {
                let best = all
                    .iter()
                    .filter(|(m, sums)| {
                        sums.contains(&(1 << i)) && m.iter().zip(cap).all(|(x, y)| *x <= y)
                    })
                    .map(|(m, _)| m.iter().map(|x| x.count_ones() as u8).sum::<u8>())
                    .min();
                assert_eq!(read, best);
            }
        }
        for l in r.losses {
            let lost = usize::from(l.lost);
            assert_eq!(l.subsets, 64);
            let possible: BTreeSet<_> = all
                .iter()
                .filter(|(m, sums)| m[lost] == 0 && rows[lost].iter().all(|r| sums.contains(r)))
                .map(|(m, _)| m.map(|k| k.count_ones() as u8))
                .collect();
            let expected: Vec<_> = possible
                .iter()
                .filter(|v| {
                    !possible
                        .iter()
                        .any(|w| w != *v && (0..4).all(|i| w[i] <= v[i]))
                })
                .copied()
                .collect();
            assert_eq!(
                l.frontier.iter().map(|f| f.counts).collect::<Vec<_>>(),
                expected
            );
            for f in l.frontier {
                assert_eq!(f.masks.map(|m| m.count_ones() as u8), f.counts);
                let sums = xor_span(&rows, f.masks);
                assert!(rows[lost].iter().all(|r| sums.contains(r)));
            }
        }
    }
}

#[test]
fn wrong_width_zero_oversized_and_extra_fields_are_invalid() {
    let mut p = plan(std::array::from_fn(|_| vec![vec![2, 1]]));
    for bad in [vec![], vec![vec![1]], vec![vec![0, 0]], vec![vec![2, 1]; 5]] {
        p.rows[3] = bad;
        assert!(search(&serde_json::to_vec(&p).unwrap()).is_err());
    }
    p.rows[3] = vec![vec![255, 1]];
    let mut obj = serde_json::to_value(p).unwrap();
    obj["qualification_evidence"] = true.into();
    assert!(search(&serde_json::to_vec(&obj).unwrap()).is_err());
}

#[test]
fn cli_reports_missing_data_even_when_repair_is_possible() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("case.json");
    let run = |p: &Plan| {
        fs::write(&path, serde_json::to_vec(p).unwrap()).unwrap();
        Command::new(env!("CARGO_BIN_EXE_qoredb-goals"))
            .args(["repair-space", "--json", "--plan"])
            .arg(&path)
            .output()
            .unwrap()
    };
    let mut p = plan([
        vec![vec![1, 0]],
        vec![vec![0, 1]],
        vec![vec![1, 1]],
        vec![vec![1, 2]],
    ]);
    assert!(run(&p).status.success());
    p.rows[3] = p.rows[0].clone();
    let output = run(&p);
    assert_eq!(output.status.code(), Some(3));
    let r: Report = serde_json::from_slice(&output.stdout).unwrap();
    assert!(!r.any_two);
    assert!(r.losses.iter().all(|l| !l.frontier.is_empty()));
    assert_eq!(r.access[9].data_reads, [Some(1), None]);
    p.rows[2] = p.rows[0].clone();
    assert!(
        search(&serde_json::to_vec(&p).unwrap()).unwrap().losses[1]
            .frontier
            .is_empty()
    );
    p.schema.clear();
    assert_eq!(run(&p).status.code(), Some(1));
}
