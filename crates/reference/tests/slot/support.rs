//! Shared helpers for the slot file trial.
use super::codec::{CAPSULE, Capsule, SECTOR, intent_bytes, map_name};
use super::fixture;
use super::history;
use super::root::{self, Gate, Meter, Root};
use qoredb::{BranchOrder, Conflict};
use std::fs;
use std::path::Path;

pub fn capsule_from(d: &fixture::Decision, scope: u8, position: u64) -> Capsule {
    let o = &d.outcome;
    let mut origin = [0u8; 40];
    let order = d.order.unwrap_or(BranchOrder { main: 0, serial: 0 });
    let fields = [
        o.base.unwrap_or(0),
        o.checked_through,
        o.sequence.unwrap_or(0),
        order.main,
        order.serial,
    ];
    for (i, word) in fields.into_iter().enumerate() {
        origin[i * 8..i * 8 + 8].copy_from_slice(&word.to_le_bytes());
    }
    let (code, index) = match o.conflict {
        Some(Conflict::Condition { index }) => (1, index),
        Some(Conflict::Write { index }) => (2, index),
        None => (0, 0),
    };
    let mut conflict = [0u8; 5];
    conflict[0] = code;
    conflict[1..5].copy_from_slice(&u32::try_from(index).unwrap().to_le_bytes());
    Capsule {
        scope,
        name: map_name(&o.request_id).unwrap(),
        intent: intent_bytes(&d.intent).unwrap(),
        origin,
        position,
        events: o.events,
        conflict,
    }
}

pub fn fixture_rows(h: &history::History) -> Vec<(fixture::Decision, Capsule)> {
    let planned = fixture::submissions(h);
    assert_eq!(planned.len(), 52);
    let mut rows = Vec::with_capacity(52);
    for (index, slots) in planned.into_iter().enumerate() {
        let mut found = None;
        for (slot, (_, entries)) in &slots {
            let scope = match *slot {
                64..=127 => 1u8,
                192..=255 => 2u8,
                _ => continue,
            };
            assert_eq!(entries.len(), 1);
            let (id, raw) = entries.iter().next().unwrap();
            let d: fixture::Decision = serde_json::from_str(raw).unwrap();
            assert_eq!(&d.outcome.request_id, id);
            let capsule = capsule_from(&d, scope, index as u64 + 1);
            assert!(found.replace((d, capsule)).is_none());
        }
        rows.push(found.expect("receipt slot"));
    }
    assert_eq!(rows.last().unwrap().0.outcome.request_id, "rq/0036");
    assert_eq!(rows.last().unwrap().0.order, None);
    rows
}

pub fn reassemble(c: &Capsule) -> Result<[u8; 128], &'static str> {
    if c.name[..9].iter().any(|&byte| byte != 0) {
        return Err("name prefix");
    }
    let mut raw = [0u8; 128];
    raw[0] = c.scope;
    raw[1..8].copy_from_slice(&c.name[9..16]);
    raw[8..72].copy_from_slice(c.intent_hex().as_bytes());
    raw[72..112].copy_from_slice(&c.origin);
    raw[112..114].copy_from_slice(&c.events.to_le_bytes());
    raw[114..119].copy_from_slice(&c.conflict);
    raw[119..127].copy_from_slice(&c.position.to_le_bytes());
    Ok(raw)
}

pub fn capsule_sectors(ordinal: u64) -> u64 {
    let offset = (ordinal - 1) * CAPSULE as u64;
    (offset + CAPSULE as u64 - 1) / SECTOR as u64 - offset / SECTOR as u64 + 1
}
pub fn absent_names() -> Vec<String> {
    (0..38)
        .map(|n| match n {
            0 => "rq/0000".into(),
            1..=30 => format!("rq/{:03}{}", (n - 1) / 10, char::from(b'a' + (n - 1) % 10)),
            _ => format!("rq/{:04}", 100 + n),
        })
        .collect()
}
pub fn write_total(m: &Meter) -> u64 {
    m.home_write + m.capsule_write + m.leaf_write + m.fault_write
}

pub fn check_plan(cold: &Path, gate: &Gate, plan: &super::files::Plan, meter: &mut Meter) {
    use super::files::select_plan;
    let mut rival = plan.clone();
    rival.after.leaves.last_mut().unwrap().digest[0] ^= 1;
    err(
        select_plan(cold, gate, &plan.before, &rival, meter),
        "off-path change",
    );
}
pub fn err<T>(result: root::Result<T>, want: &str) {
    assert_eq!(result.err(), Some(want));
}
pub fn open(
    home: &Path,
    cold: &Path,
    gate: &Gate,
    m: &mut Meter,
) -> root::Result<super::files::Home> {
    super::files::open(home, cold, gate, m)
}
pub fn resolve<'a>(
    home: &'a super::files::Home,
    gate: &Gate,
    side: bool,
    id: &str,
    m: &mut Meter,
) -> root::Result<super::files::Pending<'a>> {
    home.resolve(gate, side, id, m)
}
pub fn validate(cold: &Path, root: &Root, ordered: &[Capsule], m: &mut Meter) -> root::Result<()> {
    super::install::validate_files(
        root,
        &cold.join("directory.bin"),
        &cold.join("capsules.bin"),
        ordered,
        m,
    )
}
pub fn restore(path: &Path, bytes: &[u8], m: &mut Meter) {
    fs::write(path, bytes).unwrap();
    m.fault_write += bytes.len() as u64;
}
pub fn truncate(path: &Path, len: u64, m: &mut Meter) {
    std::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .unwrap()
        .set_len(len)
        .unwrap();
    m.fault_write += 1;
}

// Every key and pointer is still present exactly once. Moving a
// high key to the preceding leaf leaves both low keys unchanged.
pub fn crossing_ranges(
    cold: &Path,
    selected: &Root,
    dir: &[u8],
    ordered: &[Capsule],
    m: &mut Meter,
) {
    use super::{codec::Leaf, files::write_fault_page};
    let mut bad = selected.clone();
    let original = [0, 1].map(|i| {
        let start = selected.leaves[i].page as usize * SECTOR;
        <[u8; SECTOR]>::try_from(&dir[start..start + SECTOR]).unwrap()
    });
    let [mut a, mut b] = original.map(|p| Leaf::decode(&p).unwrap());
    assert_eq!(a.scope, b.scope);
    a.entries.push(b.entries.pop().unwrap());
    for (link, mut page) in bad.leaves.iter_mut().zip([a, b]) {
        page.entries.sort_unstable();
        let raw = page.encode().unwrap();
        assert_eq!(link.low, page.entries[0].0);
        link.digest = root::digest(&raw);
        write_fault_page(cold, link.page, &raw, m).unwrap();
    }
    err(validate(cold, &bad, ordered, m), "overlap");
    for (link, page) in selected.leaves.iter().zip(original) {
        write_fault_page(cold, link.page, &page, m).unwrap();
    }
}

#[test]
fn first_key_moves_left_while_capsule_crosses_a_sector() {
    use super::{files, install};
    let temp = tempfile::tempdir().unwrap();
    let cold = temp.path();
    let homes = ["a", "b"].map(|site| cold.join(site));
    for home in &homes {
        fs::create_dir(home).unwrap();
    }
    let targets = [homes[0].as_path(), homes[1].as_path()];
    let suffix = [
        "rq/0002", "rq/0003", "rq/0004", "rq/0005", "rq/0001", "rq/0000",
    ];
    let rows: Vec<_> = suffix
        .iter()
        .enumerate()
        .map(|(i, name)| Capsule {
            scope: 1,
            name: map_name(name).unwrap(),
            intent: [i as u8; 32],
            origin: [0; 40],
            position: i as u64 + 1,
            events: 0,
            conflict: [0; 5],
        })
        .collect();
    let mut m = Meter::default();
    let root = install::stage_cold(cold, [[1; 16], [2; 16]], &rows[..4], &mut m).unwrap();
    let mut gate = Gate::selected(&root);
    let mut selected = root.with_tail(rows[4]).unwrap().with_tail(rows[5]).unwrap();
    gate.publish(&root, &selected, &targets, &mut m).unwrap();
    for row in &rows[4..] {
        let next = files::archive_tail(cold, &selected, row, &gate, &mut m).unwrap();
        assert_eq!(next.leaves[0].low, row.name);
        assert_eq!(next.coverage(), Ok(6));
        gate.publish(&selected, &next, &targets, &mut m).unwrap();
        selected = next;
        let mounted = open(targets[0], cold, &gate, &mut m).unwrap();
        for (id, expected) in suffix.iter().zip(&rows) {
            let got = mounted.resolve(&gate, false, id, &mut m).unwrap();
            assert_eq!(
                mounted.finish(&gate, got, None),
                Ok(Some((expected.position, *expected)))
            );
        }
    }
    validate(cold, &selected, &rows, &mut m).unwrap();
    assert_eq!(m.update_read, 416 + 8);
    assert_eq!(m.straddle_reads, 2);
}
