//! Check geometry without a reader, then verify the installation against
//! an independent source transcript before allowing a change of authority.
use super::{
    geometry::*,
    packing::Source,
    sector::{Page, Reader},
    volume::Root,
};
use serde_json::{Value, json};
use std::path::Path;

pub fn admit(dir: &Path, root: &Root, source: &Source) -> Result<usize, String> {
    // This is a paid full comparison, not a consequence of knowing the
    // file digest. The trusted input is withdrawn after installation.
    if source.seeds != root.seeds || root.tail.is_some_and(|row| row != source.last) {
        return Err("wrong addressing or decision".into());
    }
    let expected = root.layout.encode(&source.points, &source.receipts);
    let mut reads = 0;
    for (z, s) in root.seals.iter().enumerate() {
        if s.count != expected[z].len() {
            return Err("incomplete extent".into());
        }
        let r = Reader::open(dir, z, s)?;
        reads += s.count;
        for (i, want) in expected[z].iter().enumerate() {
            if &r.read(i)? != want {
                return Err("incomplete history".into());
            }
            reads += 1;
        }
    }
    Ok(reads * 512)
}

fn pattern(i: usize, lane: usize) -> Page {
    // Label the sector, lane and far end so transposed writes are visible.
    let mut v = [0; 512];
    v[..8].copy_from_slice(&((i + 1) as u64).to_le_bytes());
    v[8] = lane as u8;
    v[511] = (i * 17 + lane + 11) as u8;
    v
}

fn check(layout: Layout) -> Value {
    let points: Vec<_> = (0..layout.buckets(false))
        .map(|i| std::array::from_fn(|j| pattern(i, j)))
        .collect();
    let receipts: Vec<_> = (0..layout.buckets(true))
        .map(|i| pattern(i, RECEIPT))
        .collect();
    let files = layout.encode(&points, &receipts);
    // Separately sealing receipts must preserve every zone offset
    // relative to the receipt plane, including parity and empty pages.
    for (whole, only) in files.iter().zip(layout.encode_receipts(&receipts)) {
        assert_eq!(&whole[layout.receipt_base()..], only);
    }
    let mut exposure = [[0usize; 2]; 5];
    let mut states = [0usize; 5];
    let mut attempts = 0;
    let mut decoded = 0;
    for (a, b) in pairs() {
        let c = class_of(a, b);
        states[c] += 1;
        let mask = survivor_mask(a, b);
        let mut get = |bucket, lane, want: &Page| {
            let mut count = 0;
            let got = layout
                .read(bucket, lane, mask, |z, off| {
                    assert!(z != a && z != b);
                    count += 1;
                    Ok(files[z][off])
                })
                .unwrap();
            assert_eq!(&got, want);
            assert!(matches!(count, 1 | 3));
            attempts += 1;
            decoded += usize::from(count == 3);
            count
        };
        let mut peak = [0; 2];
        for (i, row) in points.iter().enumerate() {
            let index = get(i, 0, &row[0]);
            for (j, halves) in row[1..].as_chunks::<2>().0.iter().enumerate() {
                let n = index + get(i, 2 * j + 1, &halves[0]) + get(i, 2 * j + 2, &halves[1]);
                peak[0] = peak[0].max(n);
            }
        }
        for (i, page) in receipts.iter().enumerate() {
            peak[1] = peak[1].max(get(i, RECEIPT, page));
        }
        let p = if layout.split && c == 4 {
            3
        } else if layout.cyclic {
            5
        } else {
            9
        };
        let r = if layout.split && c != 4 { 1 } else { 3 };
        assert_eq!(peak, [p, r]);
        exposure[c] = peak;
    }
    assert_eq!(states, [24; 5]);
    assert_eq!(attempts, 120 * (WIDTH * points.len() + receipts.len()));
    // Each source has one lost direct pair among all 120 pairs.
    assert_eq!(attempts, 120 * decoded);
    json!({"split":layout.split,"cyclic":layout.cyclic,"by_class_peak_point_and_retry":exposure,
        "pairs_by_class":states,"logical_sector_checks":attempts,"three_read_checks":decoded})
}

pub fn all() -> Vec<Value> {
    let mut results = vec![];
    for split in [false, true] {
        for cyclic in [false, true] {
            results.push(check(Layout { split, cyclic }));
        }
    }
    results
}
