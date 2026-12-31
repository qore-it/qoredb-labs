use crate::next::{Decision, Encoding, Engine, disk::digest};
use qoredb::StoreId;
use std::collections::BTreeMap;

pub(super) struct Inventory {
    pub sizes: Vec<[u64; 3]>,
    pub positions: Vec<Vec<u64>>,
    pub bases: Vec<u64>,
    pub history: String,
}

// Independent of the capture: recover demand from prior live entities,
// check submitted cuts and serialized lengths against both selected copies.
pub(super) fn check(db: &mut Engine, mut rows: Vec<Decision>) -> Inventory {
    assert_eq!(rows.len(), 1542);
    let mut cursor = db.beginning().unwrap();
    for chunk in rows.chunks(128) {
        assert_eq!(db.replay(cursor, chunk.len()).unwrap(), chunk);
        cursor.after += chunk.len() as u64;
    }
    assert!(db.replay(cursor, 1).unwrap().is_empty());
    let mut versions = BTreeMap::new();
    let mut sizes = vec![];
    let mut positions = vec![];
    let mut bases = vec![];
    for (i, triple) in rows.as_chunks::<3>().0.iter().enumerate() {
        let base = if i < 257 { 0 } else { 3 * i as u64 };
        let mut wanted = vec![];
        let mut bytes = [0; 3];
        for (j, row) in triple.iter().enumerate() {
            assert_eq!(row.position, (3 * i + j + 1) as u64);
            assert_eq!(row.outcome.base, Some(base));
            assert_eq!(row.outcome.sequence, Some(row.position));
            assert_eq!(row.branch, "main");
            assert_eq!(row.outcome.store_id, cursor.store_id);
            bytes[j] = serde_json::to_vec(row).unwrap().len() as u64;
            for event in &row.events {
                let previous = versions.insert(event.entity.clone(), event.id);
                assert_eq!(previous, event.predecessor);
                if let Some(id) = previous {
                    assert!(id.transaction <= base);
                    wanted.push(id.transaction);
                }
            }
        }
        let mut start = 0;
        for &n in db.disk.skein.widths() {
            let first = triple[start].position;
            let info = db.verify_pack(first).unwrap();
            assert_eq!(
                (info.first, usize::from(info.decisions), info.encoding),
                (first, n, Encoding::Json)
            );
            assert_eq!(
                info.bytes_per_copy,
                bytes[start..start + n].iter().sum::<u64>() + n as u64 + 1
            );
            start += n;
        }
        assert_eq!(start, 3);
        sizes.push(bytes);
        if i >= 257 {
            assert_eq!(wanted.len(), 18);
            bases.push(base);
            positions.push(wanted);
        } else {
            assert!(wanted.is_empty());
        }
    }
    // Per-store intent was checked against each submitted request before replay.
    for row in &mut rows {
        row.outcome.store_id = StoreId([0; 16]);
        row.intent.clear();
    }
    let history = digest(&serde_json::to_vec(&rows).unwrap());
    assert_eq!(
        history,
        "5bfb3af8ba5bbc148870fb34314e2134ac3d78a10f2d5b0aa145871e5e84e371"
    );
    Inventory {
        sizes,
        positions,
        bases,
        history,
    }
}
