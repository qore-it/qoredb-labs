//! Loss-matrix tests for the coded replacement trial.

use super::*;
use crate::store::Shape;

fn shape(name: &'static str) -> Shape {
    Shape {
        name,
        inner: 16,
        source: "test",
    }
}

fn origins(tag: u8) -> Vec<Vec<u8>> {
    (0..3)
        .map(|slot| {
            (0..16)
                .map(|offset| tag.wrapping_add((slot * 17 + offset * 5) as u8))
                .collect()
        })
        .collect()
}

fn sample() -> [Stripe; 2] {
    [
        store::build(shape("d"), &origins(3)).unwrap(),
        store::build(shape("a"), &origins(9)).unwrap(),
    ]
}

#[test]
fn ordered_two_zone_losses_rebuild_every_checked_symbol() {
    let root = tempfile::tempdir().unwrap();
    let stripes = sample();
    store::install(root.path(), &stripes).unwrap();
    let sources = [origins(3), origins(9)];
    let shapes = [stripes[0].shape, stripes[1].shape];
    let mut ops = NodeOps::new();
    for (lost, skip) in [(0usize, 1usize), (5, 0), (7, 6)] {
        isolate(root.path(), &stripes, lost, skip).unwrap();
        let mut reader = Reader::new(
            root.path(),
            shapes,
            [Some((lost, skip)), Some((lost, skip))],
        );
        let row = measure(&stripes, &sources, lost, skip, &mut ops, &mut reader, None).unwrap();
        restore(root.path(), &stripes, lost, skip).unwrap();
        assert_eq!(row["lost"], json!(lost));
        assert_eq!(row["symbols_checked"], json!(160));
        assert_eq!(row["degraded_nodes"], json!(2));
        assert_eq!(
            row["direct_symbols"].as_u64().unwrap() + row["degraded_symbols"].as_u64().unwrap(),
            160
        );
        for name in ["data", "aux"] {
            let stripe = &row["stripes"][name];
            let point = stripe["point_symbols"].as_u64().unwrap();
            assert_eq!(
                stripe["direct_symbols"].as_u64().unwrap() + point,
                SLOTS as u64
            );
            assert_eq!(stripe["point_reads"], json!(point * codes::HELPERS as u64));
            assert_eq!(stripe["node_reads"], json!((2 * codes::HELPERS * 8) as u64));
            assert_eq!(
                stripe["fallback_reads"],
                json!((codes::HELPERS * 5 * ROWS) as u64)
            );
            assert_eq!(stripe["recovered_sha256"], stripe["origin_sha256"]);
            assert_eq!(stripe["reads"], json!(656 + 5 * point));
        }
    }
    assert_eq!(ops.four_helper_floor(), NODES * ROWS);
}

#[test]
fn a_reader_refuses_an_absent_zone() {
    let root = tempfile::tempdir().unwrap();
    let stripes = sample();
    store::install(root.path(), &stripes).unwrap();
    let mut reader = Reader::new(
        root.path(),
        [stripes[0].shape, stripes[1].shape],
        [Some((3, 4)), Some((3, 4))],
    );
    assert!(reader.symbol(0, 3, 0).is_err());
    assert!(reader.symbol(1, 4, 2).is_err());
    assert!(reader.symbol(0, 2, 0).is_ok());
    assert_eq!(reader.logs[0].packets, 1);
}
