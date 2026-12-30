//! Necessary costs of this representation only. No simulated service rate.
use super::*;

const TARGET: u64 = 2_000_000_000_000_000;
const PAYLOAD: u64 = 472;
const WIDTH: u64 = 4;
const BANK_COUNT: u64 = BANKS as u64;

pub(super) fn bounds() -> Value {
    let f = bank::floors(Address::Position(true, 1));
    // Repeat the existing all-write and guarded eight-position shapes.
    let shapes = [8, 5].map(|writes_per_window| {
        let windows = TARGET.div_ceil(PAYLOAD * WIDTH * writes_per_window);
        let writes = writes_per_window * windows;
        let outcomes = 8 * windows;
        let events = WIDTH * writes;
        let useful = events * PAYLOAD;
        // One point per version, one receipt per outcome, and at least
        // one request and position fragment per successful transaction.
        let leaves = events + outcomes + 2 * writes;
        let busiest = leaves.div_ceil(BANK_COUNT);
        let levels = (busiest - 1).ilog2() + 2;
        let shortest_internal = u64::from(busiest.ilog2());
        let proof = shortest_internal * (4 + f.interior_bytes);
        let banks_needed = leaves.div_ceil(f.paths_per_bank);
        let roots = banks_needed * f.pointer_bytes;
        // A full tree has leaves-1 interiors. Omit leaf wrappers, keys,
        // separator values, event metadata and receipt fields except intent.
        let tree =
            (leaves - BANK_COUNT) * f.interior_bytes + (3 * events + outcomes) * f.pointer_bytes;
        let image = useful + tree + 64 * outcomes;
        assert!(useful >= TARGET && useful - writes_per_window * WIDTH * PAYLOAD < TARGET);
        assert!(busiest > f.paths_per_bank && roots > 65_536);
        let updates = [1, 2, 4].map(|columns| {
            json!({
                "columns":columns,
                "min_bank_updates":outcomes,
                "max_bank_updates":outcomes+(columns-1)*writes,
            })
        });
        json!({
            "writes_per_eight":writes_per_window,"windows":windows,
            "logical_bytes":useful,"events":events,"outcomes":outcomes,
            "min_leaves":leaves,"min_levels_in_busiest_of_four":levels,
            "min_interior_reply_bytes_there_without_level_cap":proof,
            "min_banks_with_cap":banks_needed,"min_root_bytes_with_cap":roots,
            "min_tree_bytes_four_banks_without_cap":tree,
            "min_image_bytes_four_banks_without_cap":image,
            "min_replacement_bytes_per_second_seven_days":image.div_ceil(7*86400),
            "min_audit_bytes_per_second_thirty_days":image.div_ceil(30*86400),
            "logical_updates_per_copy":updates
        })
    });
    json!({"format":f,"payload_bytes":PAYLOAD,"values_per_write":WIDTH,"shapes":shapes})
}
