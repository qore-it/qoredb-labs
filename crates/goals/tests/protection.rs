//! Independent bounded checks for protection placement, interruption and queue pressure.
use qoredb_goals::tournament::protection::{interruptions, minimal_covers};
use serde_json::Value;
use std::collections::BTreeSet;

#[path = "protection/queue.rs"]
mod queue;

fn subsets(allowed: u16) -> Vec<u16> {
    let mut out = vec![0u16];
    for bit in 0..16u16 {
        let mask = 1u16 << bit;
        if allowed & mask != 0 {
            let len = out.len();
            for i in 0..len {
                let next = out[i] | mask;
                out.push(next);
            }
        }
    }
    out
}

fn brute_covers(allowed: u16, views: &[u16]) -> Vec<u16> {
    let covering: Vec<u16> = subsets(allowed)
        .into_iter()
        .filter(|&m| views.iter().all(|&v| v & m != 0))
        .collect();
    let mut out: Vec<u16> = covering
        .iter()
        .copied()
        .filter(|&m| {
            !covering
                .iter()
                .any(|&other| other != m && other & m == other)
        })
        .collect();
    out.sort_unstable();
    out
}

fn cover_mask(value: &Value) -> Vec<u16> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap() as u16)
        .collect()
}

#[test]
fn minimal_covers_match_brute_alternative_placements() {
    let families: [&[u16]; 5] = [
        &[0b001, 0b110, 0b1100],
        &[0b0011, 0b1100],
        &[0b0001, 0b0110, 0b1000, 0b0100],
        &[0],
        &[0b1011, 0b0110],
    ];
    for allowed in 1..=0x3fu16 {
        for views in families {
            assert_eq!(
                minimal_covers(allowed, views).unwrap(),
                brute_covers(allowed, views),
                "allowed={allowed:#x} views={views:?}"
            );
        }
    }
    let views = [0b0011, 0b1100];
    let expected = vec![0b0101, 0b0110, 0b1001, 0b1010];
    assert_eq!(minimal_covers(0x1f, &views).unwrap(), expected);
    assert!(
        minimal_covers(0x1f, &views)
            .unwrap()
            .iter()
            .all(|m| m & 0b10000 == 0)
    );
    let mixed = minimal_covers(0x1f, &[1, 0b0110, 0b1100]).unwrap();
    assert_eq!(mixed, [0b0101, 0b1011]);
    assert!(minimal_covers(0xffff, &[0, 1]).unwrap().is_empty());
    assert_eq!(
        minimal_covers(0x800f, &[0x8000, 0x0001]).unwrap(),
        vec![0x8001]
    );
    assert_eq!(brute_covers(0x800f, &[0x8000, 0x0001]), vec![0x8001]);
}

#[test]
fn minimal_covers_rejects_bad_envelopes() {
    assert!(minimal_covers(0, &[1]).is_err());
    assert!(minimal_covers(1, &[]).is_err());
    assert!(minimal_covers(1, &vec![1; 257]).is_err());
    assert_eq!(minimal_covers(1, &[0]).unwrap(), Vec::<u16>::new());
    assert_eq!(minimal_covers(1, &vec![1; 256]).unwrap(), vec![1]);
}

fn pairs() -> [u8; 3] {
    [3, 5, 6]
}

fn visible(sites: u8) -> u16 {
    1 | 2 | ((sites as u16) << 2)
}

fn path_covers(holder: u16) -> Vec<u16> {
    let views: Vec<u16> = pairs().map(visible).to_vec();
    brute_covers(holder | 32 | 64, &views)
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Counts {
    cuts: u64,
    recovered: u64,
    elected_rival: u64,
    empty: u64,
    after_ack: u64,
    leader_lost: u64,
    blackout_wait: u64,
    blackout_recovered: u64,
    retry_checks: u64,
    max_union: u32,
}

impl Counts {
    fn parse(value: &Value) -> Self {
        let get = |key: &str| value[key].as_u64().unwrap();
        Self {
            cuts: get("cuts"),
            recovered: get("recovered"),
            elected_rival: get("elected_rival"),
            empty: get("empty"),
            after_ack: get("after_ack"),
            leader_lost: get("leader_lost"),
            blackout_wait: get("blackout_wait"),
            blackout_recovered: get("blackout_recovered"),
            retry_checks: get("retry_checks"),
            max_union: get("max_union") as u32,
        }
    }
}

fn enumerate_counts(holder: u16, queued: bool) -> Counts {
    let covers = path_covers(holder);
    let masks_on_axis = pairs();
    let mut counts = Counts::default();
    for _needs in [9_440usize, 15_104] {
        for first in 0..3u8 {
            for second in 0..3u8 {
                if first == second {
                    continue;
                }
                let old = 3 - first - second;
                for &m0 in &covers {
                    for &m1 in &covers {
                        let masks = [m0, m1];
                        for apply_first in 0..2usize {
                            let progress: Vec<u64> = (0..=4)
                                .map(|step| {
                                    let applied =
                                        |i: usize| step == 4 || (step == 3 && i == apply_first);
                                    let n0 = if queued && applied(0) { 9 } else { 1 };
                                    let n1 = if queued && applied(1) { 9 } else { 1 };
                                    n0 * n1
                                })
                                .collect();
                            let expected = if queued {
                                vec![1, 1, 1, 9, 81]
                            } else {
                                vec![1, 1, 1, 1, 1]
                            };
                            assert_eq!(progress, expected);
                            for step in 0..=4u8 {
                                let applied =
                                    |i: usize| step == 4 || (step == 3 && i == apply_first);
                                let accepted = |i: usize| step > i as u8;
                                let stage_list = |i: usize| -> Vec<u8> {
                                    if queued && applied(i) {
                                        (0..=8).collect()
                                    } else {
                                        vec![0]
                                    }
                                };
                                let s0 = stage_list(0);
                                let s1 = stage_list(1);
                                for &st0 in &s0 {
                                    for &st1 in &s1 {
                                        let stages = [st0, st1];
                                        for (i, &stage) in stages.iter().enumerate() {
                                            if applied(i) {
                                                let original = stage != 8;
                                                let staged = stage >= 6;
                                                let can_retire = applied(i)
                                                    && accepted(i)
                                                    && stage >= 7
                                                    && staged;
                                                assert!(
                                                    original || can_retire,
                                                    "unverified destination reclaimed"
                                                );
                                            }
                                        }
                                        let ack = (0..2).all(|i| accepted(i) && applied(i));
                                        assert_eq!(ack, step == 4);
                                        for &survivors in &masks_on_axis {
                                            for &sites in &masks_on_axis {
                                                let reach = visible(sites);
                                                let blackout = visible(0);
                                                let mut available = 0usize;
                                                let mut complete = true;
                                                for (i, (&stage, &holders)) in
                                                    stages.iter().zip(&masks).enumerate()
                                                {
                                                    let member =
                                                        if i == 0 { first } else { second };
                                                    if survivors & (1 << member) == 0 {
                                                        continue;
                                                    }
                                                    if !accepted(i) {
                                                        continue;
                                                    }
                                                    let published = stage >= 6;
                                                    let original = stage != 8;
                                                    let rec_site = (published && reach & 1 != 0)
                                                        || (original && holders & reach != 0);
                                                    assert!(rec_site, "lost accepting bytes");
                                                    available += 1;
                                                    let rec_black = (published
                                                        && blackout & 1 != 0)
                                                        || (original && holders & blackout != 0);
                                                    complete &= rec_black;
                                                }
                                                let must_see = step >= 2
                                                    || (step == 1 && survivors & (1 << first) != 0);
                                                assert_eq!(
                                                    available > 0,
                                                    must_see,
                                                    "lost or invented durable acceptance"
                                                );
                                                let rival_survives = survivors & (1 << old) != 0;
                                                let chosen_some = available > 0 || rival_survives;
                                                let chosen_active = available > 0;
                                                assert_eq!(
                                                    chosen_active, must_see,
                                                    "adopted stale continuation"
                                                );
                                                counts.cuts += 1;
                                                if chosen_some {
                                                    counts.recovered += 1;
                                                    if !must_see {
                                                        counts.elected_rival += 1;
                                                    }
                                                    let replay = if step == 4 && must_see {
                                                        0u16
                                                    } else {
                                                        0xff
                                                    };
                                                    let copy =
                                                        if available == 2 { 0 } else { 0xff };
                                                    let adoption = if step < 2 { 0xff } else { 0 };
                                                    counts.max_union = counts.max_union.max(
                                                        (replay | copy | adoption).count_ones(),
                                                    );
                                                    if step == 4 {
                                                        counts.after_ack += 1;
                                                        if survivors & (1 << first) == 0 {
                                                            counts.leader_lost += 1;
                                                        }
                                                        counts.retry_checks += 16;
                                                        if complete {
                                                            counts.blackout_recovered += 1;
                                                        } else {
                                                            counts.blackout_wait += 1;
                                                        }
                                                    }
                                                } else {
                                                    assert!(
                                                        !must_see && !rival_survives,
                                                        "lost surviving ballot"
                                                    );
                                                    counts.empty += 1;
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    counts
}

#[test]
fn interruptions_observations_and_failures_match_enumeration() {
    let result = interruptions().unwrap();
    let paths = result["paths"].as_array().unwrap();
    assert_eq!(paths.len(), 3);
    for (index, (name, holder, queued)) in [
        ("append", 1u16, false),
        ("local", 2u16, true),
        ("detached", 4u16 | 8 | 16, true),
    ]
    .into_iter()
    .enumerate()
    {
        let report = &paths[index];
        assert_eq!(report["path"].as_str().unwrap(), name);
        let covers = path_covers(holder);
        assert_eq!(cover_mask(&report["placements"]["minimal"]), covers);
        assert_eq!(
            cover_mask(&report["placements"]["after_blackout"]),
            brute_covers(holder | 32 | 64, &[visible(0)])
        );
        assert!(cover_mask(&report["placements"]["shared_directory"]).is_empty());
        let mut expected_witnesses = BTreeSet::new();
        for &m in &covers {
            for bit in 0..16u8 {
                if m & (1u16 << bit) == 0 {
                    continue;
                }
                let after = m ^ (1u16 << bit);
                let site = *pairs().iter().find(|&&s| visible(s) & after == 0).unwrap();
                assert!(expected_witnesses.insert((m, bit, site)));
            }
        }
        let witnesses = report["placements"]["deletion_witnesses"]
            .as_array()
            .unwrap();
        let actual_witnesses: BTreeSet<(u16, u8, u8)> = witnesses
            .iter()
            .map(|w| {
                (
                    w["mask"].as_u64().unwrap() as u16,
                    w["drop"].as_u64().unwrap() as u8,
                    w["surviving_sites"].as_u64().unwrap() as u8,
                )
            })
            .collect();
        assert_eq!(actual_witnesses, expected_witnesses);
        assert_eq!(witnesses.len(), expected_witnesses.len());
        assert_eq!(
            Counts::parse(&report["observations"]),
            enumerate_counts(holder, queued),
            "path={name}"
        );
        let stages = report["shortcuts"]["interruptions"].as_array().unwrap();
        let names = [
            "source",
            "torn",
            "buffered",
            "protected",
            "verified",
            "published",
            "read_back",
            "unpinned",
            "reclaimed",
        ];
        assert_eq!(stages.len(), names.len());
        for (idx, stage) in stages.iter().enumerate() {
            assert_eq!(stage["stage"].as_str().unwrap(), names[idx]);
            assert_eq!(stage["can_retire"].as_bool().unwrap(), idx >= 7);
            assert_eq!(stage["lost_if_removed"].as_bool().unwrap(), idx < 6);
        }
        assert_eq!(report["shortcuts"]["substitutions_refused"], 8);
        assert_eq!(report["shortcuts"]["single_external_copy_lost"], true);
        assert_eq!(report["shortcuts"]["unprotected_completion_lost"], true);
    }
    let locations: Vec<&str> = result["locations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(
        locations,
        [
            "home",
            "local",
            "detached0",
            "detached1",
            "detached2",
            "shared",
            "volatile"
        ]
    );
    let admission = result["admission"].as_array().unwrap();
    assert_eq!(admission.len(), 4);
    for (closed, row) in admission.iter().enumerate() {
        let pending = 0xffu32 << (8 * closed);
        let prior = (1u32 << (8 * closed)) - 1;
        let (mut accepted, mut refused) = (0u64, 0u64);
        for indexed in 0..=prior.min(255) {
            let replay = prior & 0xff & !indexed;
            if (replay | pending).count_ones() <= 8 {
                accepted += 1;
            } else {
                refused += 1;
            }
        }
        assert_eq!(row["closed"].as_u64().unwrap(), closed as u64);
        assert_eq!(row["installed"].as_u64().unwrap(), 8);
        assert_eq!(
            row["replay_only"].as_u64().unwrap(),
            8 * (closed as u64 + 1)
        );
        assert_eq!(row["index_subsets_admitted"].as_u64().unwrap(), accepted);
        assert_eq!(row["index_subsets_refused"].as_u64().unwrap(), refused);
    }
}
