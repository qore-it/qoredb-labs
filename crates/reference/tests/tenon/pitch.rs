//! Pitch witness: immediate seven right shifts versus one grouped final image.
use super::codec::Capsule;
use super::format::{Leaf, LeafPin, Prefix};
use super::gate::{Gate, Meter};
use super::route::{Interrupt, Kind, submit, submit_group};
use super::store::Store;
use super::support::{capsule, check_all, load_leaf, name_for, suffix_value};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

// Let the duplicate control permute ordinary slots for free. Count
// only new identities in each leaf and its changed 12-byte minimum.
fn duplicate(previous: &[Leaf], next: &[Leaf]) -> (u64, u64) {
    assert_eq!(previous.len(), next.len());
    let members = |l: &Leaf| {
        let mut set = std::collections::BTreeSet::from([(l.pivot.suffix, l.pivot.ordinal)]);
        set.extend(l.residuals.iter().flatten().map(|s| (s.suffix, s.ordinal)));
        set
    };
    let mut count = (0, 0);
    for (before, after) in previous.iter().zip(next) {
        assert_eq!(before.id, after.id);
        count.0 += members(after).difference(&members(before)).count() as u64;
        count.1 += u64::from(before.pivot.suffix != after.pivot.suffix);
    }
    count
}

fn snapshot(s: &Store, g: &Gate, p: Prefix, m: &mut Meter) -> Vec<Leaf> {
    g.route(p)
        .unwrap()
        .iter()
        .map(|r| load_leaf(s, p, r, m).unwrap())
        .collect()
}

fn compare(counts: (u64, u64), delta: &Meter) -> Value {
    let duplicate = counts.0 * 20 + counts.1 * 12;
    let promoted = 20 * (delta.logical_pivots + delta.logical_residuals);
    assert_eq!(counts, (delta.logical_residuals, delta.logical_pivots));
    assert_eq!(promoted, duplicate + counts.1 * 8);
    json!({"duplicate_slot_changes":counts.0,"cut_changes":counts.1,
        "duplicate_bytes":duplicate,"promoted_bytes":promoted})
}

fn pitch_setup(
    store: &Store,
    gate: &Gate,
    writer: &mut super::gate::Writer,
    m: &mut Meter,
) -> (Vec<Capsule>, u64) {
    let prefix = Prefix { scope: 1, high: 7 };
    let mut rows = Vec::new();
    let mut tag = 1u64;
    let values: Vec<u64> = (1..=32u64).map(|x| 10 * x).chain([325, 85]).collect();
    for v in values {
        let row = capsule(1, name_for(prefix.high, suffix_value(v)), tag);
        assert_eq!(
            submit(store, gate, writer, &row, Interrupt::None, m)
                .unwrap()
                .ordinal,
            tag
        );
        rows.push(row);
        tag += 1;
    }
    let route = gate.route(prefix).unwrap();
    let occupancy: Vec<u8> = route.iter().map(LeafPin::count).collect();
    assert_eq!(occupancy, vec![8, 1, 8, 8, 8, 1]);
    (rows, tag)
}

fn pitch_immediate(root: &Path) -> (Meter, Value, Vec<Leaf>) {
    let dir = root.join("pitch-immediate");
    let mut m = Meter::default();
    let store = Store::create(&dir, &mut m).unwrap();
    let gate = store.gate.clone();
    let mut writer = store.open_writer(&gate, &mut m).unwrap();
    let (mut rows, mut tag) = pitch_setup(&store, &gate, &mut writer, &mut m);
    let prefix = Prefix { scope: 1, high: 7 };
    let mut oracle = Meter::default();
    let mut states = snapshot(&store, &gate, prefix, &mut oracle);
    let mut counts = (0, 0);
    let before = m.clone();
    for v in 171..=177u64 {
        let row = capsule(1, name_for(prefix.high, suffix_value(v)), tag);
        let res = submit(&store, &gate, &mut writer, &row, Interrupt::None, &mut m).unwrap();
        assert_eq!((res.stats.carry_right, res.stats.carry_left), (2, 0));
        let after = snapshot(&store, &gate, prefix, &mut oracle);
        let (cells, cuts) = duplicate(&states, &after);
        counts.0 += cells;
        counts.1 += cuts;
        states = after;
        rows.push(row);
        tag += 1;
    }
    let delta = m.diff(&before);
    assert_eq!((delta.logical_pivots, delta.logical_residuals), (14, 21));
    assert_eq!((delta.pivot_writes, delta.residual_writes), (14, 21));
    assert_eq!(delta.tape_writes, 7);
    check_all(&store, &gate, &rows, &mut oracle).unwrap();
    let before_left = m.clone();
    let row = capsule(1, name_for(prefix.high, suffix_value(178)), tag);
    let res = submit(&store, &gate, &mut writer, &row, Interrupt::None, &mut m).unwrap();
    assert_eq!((res.stats.carry_right, res.stats.carry_left), (0, 2));
    let left_delta = m.diff(&before_left);
    assert_eq!(
        (left_delta.logical_pivots, left_delta.logical_residuals),
        (2, 3)
    );
    rows.push(row);
    check_all(&store, &gate, &rows, &mut m).unwrap();
    let after = gate.route(prefix).unwrap();
    (
        m,
        json!({
            "occupancy_start": [8,1,8,8,8,1],
            "seven_right_logical_pivots": delta.logical_pivots,
            "seven_right_logical_residuals": delta.logical_residuals,
            "seven_right_changes": delta.logical_pivots + delta.logical_residuals,
            "seven_right_pivot_writes": delta.pivot_writes,
            "seven_right_residual_writes": delta.residual_writes,
            "seven_right_write_bytes": delta.pivot_write_bytes + delta.residual_write_bytes,
            "seven_right_delta": delta,
            "membership_control":compare(counts,&delta),
            "oracle":oracle,
            "left_update_delta": left_delta,
            "states_after_right": states.iter().map(|l| (l.id, l.pivot.suffix, l.count())).collect::<Vec<_>>(),
            "leaves_after_left": after.len(),
            "rechecked_rows": rows.len(),
        }),
        states,
    )
}

fn pitch_grouped(root: &Path) -> (Meter, Value, Vec<Leaf>) {
    let dir = root.join("pitch-grouped");
    let mut m = Meter::default();
    let store = Store::create(&dir, &mut m).unwrap();
    let gate = store.gate.clone();
    let mut writer = store.open_writer(&gate, &mut m).unwrap();
    let (mut rows, mut tag) = pitch_setup(&store, &gate, &mut writer, &mut m);
    let prefix = Prefix { scope: 1, high: 7 };
    let before_route = gate.route(prefix).unwrap();
    let mut oracle = Meter::default();
    let original = snapshot(&store, &gate, prefix, &mut oracle);
    let before = m.clone();
    let mut group = Vec::new();
    for v in 171..=177u64 {
        group.push(capsule(1, name_for(prefix.high, suffix_value(v)), tag));
        tag += 1;
    }
    let group_size = group.len();
    let res = submit_group(&store, &gate, &mut writer, &group, Interrupt::None, &mut m).unwrap();
    assert_eq!((res.kind, res.ordinal), (Kind::Group, 41));
    let delta = m.diff(&before);
    assert_eq!((delta.logical_pivots, delta.logical_residuals), (2, 21));
    assert_eq!((delta.pivot_writes, delta.residual_writes), (2, 3));
    assert_eq!(delta.tape_writes, 7);
    assert_eq!((delta.groups_submitted, delta.new_leaves), (1, 0));
    rows.extend(group);
    check_all(&store, &gate, &rows, &mut m).unwrap();
    let after_route = gate.route(prefix).unwrap();
    let states = snapshot(&store, &gate, prefix, &mut oracle);
    let counts = duplicate(&original, &states);
    let unchanged: Vec<bool> = (0..after_route.len())
        .map(|i| {
            before_route.get(i).is_some_and(|old| {
                old.pivot == after_route[i].pivot
                    && old.pivot_pin == after_route[i].pivot_pin
                    && old.residual_pin == after_route[i].residual_pin
                    && old.residual_count == after_route[i].residual_count
            })
        })
        .collect();
    assert_eq!(unchanged, vec![true, true, true, false, false, false]);
    let tape = fs::read(dir.join("tape.bin")).unwrap();
    assert_eq!(tape.len(), rows.len() * 96);
    (
        m,
        json!({
            "group_size": group_size,
            "group_logical_pivots": delta.logical_pivots,
            "group_logical_residuals": delta.logical_residuals,
            "group_changes": delta.logical_pivots + delta.logical_residuals,
            "group_pivot_writes": delta.pivot_writes,
            "group_residual_writes": delta.residual_writes,
            "group_write_bytes": delta.pivot_write_bytes + delta.residual_write_bytes,
            "group_delta": delta,
            "membership_control":compare(counts,&delta),
            "oracle":oracle,
            "unchanged_neighbors": unchanged.iter().filter(|&&b| b).count(),
            "rows_verified": rows.len(),
            "tape_bytes": tape.len(),
        }),
        states,
    )
}

pub fn edges(root: &Path) -> (Meter, Value) {
    let (format_meter, format_value) = super::checks::format_checks();
    let (scoped_meter, scoped) = super::checks::scoped_cases(root);
    let (imm_meter, immediate, immediate_states) = pitch_immediate(root);
    let (grp_meter, grouped, grouped_states) = pitch_grouped(root);
    assert_eq!(immediate_states, grouped_states);
    for name in ["tape.bin", "tape.seal"] {
        let immediate = fs::read(root.join("pitch-immediate").join(name)).unwrap();
        let grouped = fs::read(root.join("pitch-grouped").join(name)).unwrap();
        assert!(immediate.starts_with(&grouped));
    }
    let mut work = Meter::default();
    for meter in [&format_meter, &scoped_meter, &imm_meter, &grp_meter] {
        work.merge(meter);
    }
    (
        work,
        json!({
            "format": format_value,
            "scoped": scoped,
            "pitch_immediate": immediate,
            "pitch_grouped": grouped,
            "grouped_equals_immediate_states": true,
        }),
    )
}
