//! Independent finite placement checks for the Welt lower bound.

use serde_json::{Value, json};

fn ceil(a: u64, b: u64) -> u64 {
    a.div_ceil(b)
}

pub fn lower(b: u64, s: u64, o: u64, g: u64, lines: u64, name_lines: u64) -> u64 {
    assert!(g > 0 && o <= g && 2 * o >= g);
    assert!(g * lines >= b * (s + o));
    let slack = g * lines - b * (s + o);
    let base = (b - 1) * ceil(s + o, g);
    if o == g {
        return base;
    }
    let z = lines - name_lines;
    let credit = (slack + o) / (g - o);
    let second = (b - 1) * ceil(s, g) + 2 * z - credit.min(2 * z);
    base.max(second)
}

struct Checked {
    lines: u64,
    name_lines: u64,
    slack: u64,
    touches: Vec<u64>,
    active: Vec<u64>,
    bound: u64,
}

fn inspect(b: u64, s: u64, o: u64, g: u64, lines: &[Vec<(u64, u64)>]) -> Checked {
    let l = lines.len() as u64;
    for line in lines {
        assert_eq!(line.len(), b as usize);
        let load: u64 = line.iter().map(|(name, pos)| name + pos).sum();
        assert!(load <= g, "line load {load} exceeds {g}");
    }
    for i in 0..b as usize {
        let name: u64 = lines.iter().map(|line| line[i].0).sum();
        let pos: u64 = lines.iter().map(|line| line[i].1).sum();
        assert_eq!((name, pos), (s, o), "slot {i} totals");
    }
    let name_lines = lines
        .iter()
        .filter(|line| line.iter().any(|(name, _)| *name > 0))
        .count() as u64;
    let slack = g * l - b * (s + o);
    let mut touches = vec![0_u64; b as usize];
    for line in lines {
        for (i, (name, pos)) in line.iter().enumerate() {
            if name + pos > 0 {
                touches[i] += 1;
            }
        }
    }
    let total: u64 = touches.iter().sum();
    let active = (0..b as usize)
        .map(|i| total - touches[i])
        .collect::<Vec<_>>();
    let bound = lower(b, s, o, g, l, name_lines);
    assert!(active.iter().all(|&t| t >= bound));
    Checked {
        lines: l,
        name_lines,
        slack,
        touches,
        active,
        bound,
    }
}

struct Dist {
    load: Vec<u8>,
    name: u64,
    pos: u64,
}

fn compositions(total: u64, parts: usize, max: u64) -> Vec<Vec<u8>> {
    fn rec(at: usize, rem: u64, parts: usize, max: u64, cur: &mut Vec<u8>, out: &mut Vec<Vec<u8>>) {
        if at + 1 == parts {
            if rem <= max {
                cur.push(rem as u8);
                out.push(cur.clone());
                cur.pop();
            }
            return;
        }
        for v in 0..=max.min(rem) {
            cur.push(v as u8);
            rec(at + 1, rem - v, parts, max, cur, out);
            cur.pop();
        }
    }
    let mut out = Vec::new();
    rec(0, total, parts, max, &mut Vec::new(), &mut out);
    out
}

fn distributions(s: u64, o: u64, g: u64, l: usize) -> Vec<Dist> {
    let names = compositions(s, l, g);
    let positions = compositions(o, l, g);
    let mut out = Vec::new();
    for n in &names {
        for p in &positions {
            if (0..l).any(|j| u64::from(n[j]) + u64::from(p[j]) > g) {
                continue;
            }
            let (mut name, mut pos) = (0_u64, 0_u64);
            let mut load = Vec::with_capacity(l);
            for j in 0..l {
                if n[j] > 0 {
                    name |= 1 << j;
                }
                if p[j] > 0 {
                    pos |= 1 << j;
                }
                load.push(n[j] + p[j]);
            }
            out.push(Dist { load, name, pos });
        }
    }
    out
}

struct Stats {
    placements: u64,
    rotations: u64,
    tight: u64,
    strict: u64,
    violations: u64,
    min_t: Vec<u64>,
}

fn enumerate(b: usize, s: u64, o: u64, g: u64, l: usize, dists: &[Dist]) -> Stats {
    #[derive(Clone, Copy)]
    struct Shape {
        b: usize,
        l: usize,
        s: u64,
        o: u64,
        g: u64,
    }
    fn walk(
        slot: usize,
        shape: Shape,
        dists: &[Dist],
        used: &mut [u8],
        names: &mut [u64],
        positions: &mut [u64],
        stats: &mut Stats,
    ) {
        let Shape { b, l, s, o, g } = shape;
        if slot == b {
            let mut touched = [0_u64; 8];
            let mut total = 0_u64;
            let mut name_lines = 0_u64;
            for j in 0..l {
                if names[j] != 0 {
                    name_lines += 1;
                }
                let mask = names[j] | positions[j];
                total += u64::from(mask.count_ones());
                for (i, touch) in touched.iter_mut().enumerate().take(b) {
                    if mask >> i & 1 == 1 {
                        *touch += 1;
                    }
                }
            }
            let bound = lower(b as u64, s, o, g, l as u64, name_lines);
            stats.placements += 1;
            for (i, &skipped) in touched.iter().take(b).enumerate() {
                let t = total - skipped;
                stats.rotations += 1;
                stats.violations += u64::from(t < bound);
                stats.tight += u64::from(t == bound);
                stats.strict += u64::from(t > bound);
                stats.min_t[i] = stats.min_t[i].min(t);
            }
            return;
        }
        let bit = 1_u64 << slot;
        for d in dists {
            if (0..l).any(|j| u16::from(used[j]) + u16::from(d.load[j]) > g as u16) {
                continue;
            }
            for j in 0..l {
                used[j] += d.load[j];
                if d.name >> j & 1 == 1 {
                    names[j] |= bit;
                }
                if d.pos >> j & 1 == 1 {
                    positions[j] |= bit;
                }
            }
            walk(slot + 1, shape, dists, used, names, positions, stats);
            for j in 0..l {
                used[j] -= d.load[j];
                if d.name >> j & 1 == 1 {
                    names[j] &= !bit;
                }
                if d.pos >> j & 1 == 1 {
                    positions[j] &= !bit;
                }
            }
        }
    }
    let mut stats = Stats {
        placements: 0,
        rotations: 0,
        tight: 0,
        strict: 0,
        violations: 0,
        min_t: vec![u64::MAX; b],
    };
    let mut used = vec![0_u8; l];
    let mut names = vec![0_u64; l];
    let mut positions = vec![0_u64; l];
    walk(
        0,
        Shape { b, l, s, o, g },
        dists,
        &mut used,
        &mut names,
        &mut positions,
        &mut stats,
    );
    assert_eq!(stats.violations, 0);
    assert!(stats.min_t.iter().all(|&t| t == stats.min_t[0]));
    stats
}

const HEDDLE: [[(usize, u64, u64); 3]; 4] = [
    [(0, 8, 0), (4, 4, 0), (7, 0, 6)],
    [(1, 8, 0), (4, 4, 0), (8, 0, 6)],
    [(2, 8, 0), (5, 4, 4), (7, 0, 2)],
    [(3, 8, 0), (6, 4, 4), (8, 0, 2)],
];

fn partial_heddle(slots: usize) -> Vec<Vec<(u64, u64)>> {
    let mut ids = HEDDLE[..slots]
        .iter()
        .flat_map(|slot| slot.iter().map(|(line, _, _)| *line))
        .collect::<Vec<_>>();
    ids.sort_unstable();
    ids.dedup();
    let mut lines = vec![vec![(0_u64, 0_u64); slots]; ids.len()];
    for (slot, desc) in HEDDLE[..slots].iter().enumerate() {
        for &(line, name, pos) in desc {
            let at = ids.binary_search(&line).expect("line present");
            lines[at][slot] = (name, pos);
        }
    }
    lines
}

pub fn verify() -> Value {
    const CASES: &[(u64, u64, u64, u64, &[usize])] = &[
        (2, 1, 1, 2, &[2, 3]),
        (3, 1, 1, 2, &[3, 4]),
        (2, 1, 2, 3, &[2, 3, 4]),
        (3, 1, 2, 3, &[3, 4]),
        (2, 1, 2, 4, &[2, 3]),
        (3, 1, 2, 4, &[3, 4]),
        (2, 1, 3, 4, &[2, 3]),
        (3, 1, 3, 4, &[3]),
        (2, 2, 2, 4, &[2, 3]),
        (2, 1, 2, 2, &[3, 4]),
    ];
    let (mut placements, mut rotations, mut tight, mut strict) = (0_u64, 0_u64, 0_u64, 0_u64);
    let (mut tight_zero_slack, mut tight_positive_slack, mut max_slack) = (0_u64, 0_u64, 0_u64);
    let mut rows = Vec::new();
    for &(b, s, o, g, ls) in CASES {
        for &l in ls {
            let dists = distributions(s, o, g, l);
            let stats = enumerate(b as usize, s, o, g, l, &dists);
            let slack = g * l as u64 - b * (s + o);
            if slack == 0 {
                tight_zero_slack += stats.tight;
            } else {
                tight_positive_slack += stats.tight;
            }
            max_slack = max_slack.max(slack);
            placements += stats.placements;
            rotations += stats.rotations;
            tight += stats.tight;
            strict += stats.strict;
            rows.push(json!({
                "b": b, "s": s, "o": o, "g": g, "L": l, "slack": slack,
                "placements": stats.placements, "rotations": stats.rotations,
                "min_T": stats.min_t, "tight": stats.tight, "strict": stats.strict
            }));
        }
    }
    assert!(strict > 0 && tight_zero_slack > 0 && tight_positive_slack > 0);

    let mut spare_lines = vec![vec![(0_u64, 0_u64); 3]; 3];
    spare_lines[0][0].0 = 1;
    spare_lines[0][1].0 = 1;
    spare_lines[0][2].0 = 1;
    spare_lines[1][0].1 = 1;
    spare_lines[1][1].1 = 2;
    spare_lines[2][0].1 = 1;
    spare_lines[2][2].1 = 2;
    let spare = inspect(3, 1, 2, 3, &spare_lines);
    assert_eq!(
        (spare.name_lines, spare.slack, spare.bound, spare.active[0]),
        (1, 0, 4, 4)
    );
    let no_spare_credit = 2 * ceil(1, 3) + 2 * (3 - 1);
    assert_eq!(no_spare_credit, 6);

    let mut strict_lines = vec![vec![(0_u64, 0_u64); 3]; 3];
    strict_lines[0][0] = (1, 2);
    strict_lines[1][1] = (1, 1);
    strict_lines[1][2] = (1, 0);
    strict_lines[2][1] = (0, 1);
    strict_lines[2][2] = (0, 2);
    let bound_slack = inspect(3, 1, 2, 3, &strict_lines);
    assert_eq!(
        (
            bound_slack.name_lines,
            bound_slack.slack,
            bound_slack.bound,
            bound_slack.active[2]
        ),
        (2, 0, 2, 3)
    );

    let mut slack_lines = vec![vec![(0_u64, 0_u64); 2]; 2];
    slack_lines[0][0] = (1, 2);
    slack_lines[0][1] = (1, 0);
    slack_lines[1][1] = (0, 2);
    let positive_slack = inspect(2, 1, 2, 4, &slack_lines);
    assert_eq!(
        (
            positive_slack.name_lines,
            positive_slack.slack,
            positive_slack.bound,
            positive_slack.active[1]
        ),
        (1, 2, 1, 1)
    );

    let mut partial = Vec::new();
    let expected = [(24, 16), (40, 24), (56, 40), (72, 56)];
    for slots in 1..=4_usize {
        let lines = partial_heddle(slots);
        let checked = inspect(slots as u64, 12, 6, 8, &lines);
        assert_eq!(
            (checked.lines * 8, checked.name_lines * 8),
            expected[slots - 1]
        );
        assert!(checked.active.iter().all(|&t| t == checked.bound));
        partial.push(json!({
            "slots": slots, "lines": checked.lines, "name_lines": checked.name_lines,
            "position_only": checked.lines - checked.name_lines,
            "bytes": checked.lines * 8, "scan_bytes": checked.name_lines * 8,
            "slack": checked.slack, "T": checked.active, "bound": checked.bound
        }));
    }

    let mut tight_lines = vec![vec![(0_u64, 0_u64); 4]; 9];
    tight_lines[0][0].0 = 8;
    tight_lines[1][0].0 = 4;
    tight_lines[1][1].0 = 4;
    tight_lines[2][1].0 = 8;
    tight_lines[3][2].0 = 8;
    tight_lines[4][2].0 = 4;
    tight_lines[4][3].0 = 4;
    tight_lines[5][3].0 = 8;
    tight_lines[6][0].1 = 2;
    tight_lines[6][1].1 = 6;
    tight_lines[7][0].1 = 2;
    tight_lines[7][2].1 = 6;
    tight_lines[8][0].1 = 2;
    tight_lines[8][3].1 = 6;
    let tight_zero = inspect(4, 12, 6, 8, &tight_lines);
    assert_eq!(
        (
            tight_zero.lines,
            tight_zero.name_lines,
            tight_zero.slack,
            tight_zero.bound
        ),
        (9, 6, 0, 9)
    );
    assert_eq!((tight_zero.touches[0], tight_zero.active[0]), (5, 9));
    assert_eq!(tight_zero.touches[1..].iter().sum::<u64>(), 9);

    json!({
        "formula": "max((b-1)ceil((s+o)/g),(b-1)ceil(s/g)+max(0,2z-floor((slack+o)/(g-o)))) for g/2<=o<g; base bound only at o=g",
        "enumeration": {
            "placements": placements, "rotations": rotations, "tight": tight, "strict": strict,
            "violations": 0, "min_T_by_unvisited_equal": true,
            "zero_slack_tight": tight_zero_slack, "positive_slack_tight": tight_positive_slack,
            "max_slack": max_slack, "cases": rows
        },
        "spare_credit_witness": {
            "b": 3, "s": 1, "o": 2, "g": 3, "L": 3, "name_lines": spare.name_lines,
            "position_only": 2, "slack": spare.slack, "unvisited": 0,
            "T": spare.active[0], "bound": spare.bound,
            "bound_without_unvisited_credit": no_spare_credit,
            "placement": "line0 names of 0,1,2; line1 pos0:1,pos1:2; line2 pos0:1,pos2:2"
        },
        "bound_slack_witness": {
            "b": 3, "s": 1, "o": 2, "g": 3, "L": 3, "name_lines": bound_slack.name_lines,
            "position_only": 1, "slack": bound_slack.slack, "unvisited": 2,
            "T": bound_slack.active[2], "bound": bound_slack.bound,
            "gap": bound_slack.active[2] - bound_slack.bound,
            "note": "U=2 name capacity forces a split; incidence bound is not always attained"
        },
        "positive_slack_witness": {
            "b": 2, "s": 1, "o": 2, "g": 4, "L": 2, "name_lines": positive_slack.name_lines,
            "position_only": 1, "slack": positive_slack.slack, "unvisited": 1,
            "T": positive_slack.active[1], "bound": positive_slack.bound
        },
        "heddle_partial": partial,
        "tight_zero_padding": {
            "b": 4, "s": 12, "o": 6, "g": 8, "L": tight_zero.lines as u64,
            "name_lines": tight_zero.name_lines, "position_only": 3, "slack": tight_zero.slack,
            "scan_bytes": tight_zero.name_lines * 8, "touches": tight_zero.touches,
            "T_by_unvisited": tight_zero.active, "unvisited": 0, "T": tight_zero.active[0],
            "active_touches": tight_zero.touches[1..].iter().sum::<u64>(),
            "bound": tight_zero.bound, "base_bound": 9, "second_bound": 9,
            "placement": "6 packed name lines; lines6-8 each pos0:2 plus pos1/2/3:6"
        },
        "limits": "finite generated bit placements only; logical units, not device or population evidence"
    })
}
