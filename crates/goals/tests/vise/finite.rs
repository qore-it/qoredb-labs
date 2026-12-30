//! Finite checks for Vise: prefix orientation cost, capacity-feasible
//! final assignments, suffix enumeration and correction-sector pressure.

#[path = "finite/model.rs"]
mod model;
#[path = "finite/pages.rs"]
mod pages;
#[path = "finite/suffix.rs"]
mod suffix;

use serde_json::{Value, json};

pub fn verify() -> Value {
    let prefix = vec![model::prefix_row(1), model::prefix_row(2)];
    let suffix = suffix::report();
    let pages = pages::report();
    json!({
        "model": "four K_b,b prefix components with complete 2b by 2b suffix",
        "b_values": [1, 2],
        "prefix": prefix,
        "suffix_enumeration": suffix,
        "correction_pages": pages,
        "all_checks": true,
        "limits": [
            "exhaustive only on the listed finite b=1,2 prefix/suffix grids",
            "page pressure is a synthetic b=1 two-gadget correction-sector model",
            "no hardware timing, weekly rate, qualification, promotion or deployment claim"
        ]
    })
}
