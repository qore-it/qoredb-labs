//! `{"op":"code_window"}` across every placement mode: the exact seventeen
//! fields, the mode-dependent limit, empty counters without an installed mask
//! mode, and the unchanged thirteen-field placement report.

use std::fs;

use serde_json::{Value, json};

use crate::harness::*;
use crate::layout::*;
use crate::support::*;
use crate::window_support::assert_window;
use crate::wire::*;

#[test]
fn old_modes_report_seventeen_fields_at_limit_zero() {
    for mode in [None, Some("cycle"), Some("balanced")] {
        let temp = workspace();
        let seeded = seed_placed(&temp, 6, mode);
        let socket = temp.path().join("old.sock");
        let mut server = Server::start(&placement_spec(&seeded.root, &socket, &seeded.code));
        assert_eq!(
            server.ready["code_placement"],
            json!(mode.unwrap_or("digest")),
            "{}",
            server.ready
        );
        let mut client = Client::connect(&socket).expect("connect old mode");

        let window = client.ok(json!({"op": "code_window"}));
        assert_window(&window);
        assert_eq!(window["mode"], json!(mode.unwrap_or("digest")), "{window}");
        assert_eq!(window["limit"], json!(0), "{window}");
        for field in [
            "decisions",
            "visible_ranges",
            "preview_ranges",
            "preview_bytes",
            "max_visible",
            "max_backlog",
            "edits",
            "planning_us",
            "max_planning_us",
        ] {
            assert_eq!(
                window[field],
                json!(0),
                "{field} without a mask mode: {window}"
            );
        }
        assert_eq!(window["last_mask"], Value::Null, "{window}");
        assert_eq!(window["last_visible"], json!(0), "{window}");
        assert_eq!(window["head"], json!(seeded.transactions), "{window}");
        assert_eq!(
            window["external_through"],
            json!(seeded.transactions),
            "{window}"
        );
        assert_eq!(
            window["external_ranges"],
            json!(seeded.external_ranges),
            "{window}"
        );

        let document = temp.path().join("old-window.json");
        fs::write(&document, "{\"op\":\"code_window\"}").expect("write window request");
        let requested = cli(&["request", "--socket", path_of(&socket), path_of(&document)]);
        assert_eq!(requested, window, "the request document differs: {mode:?}");
        stop_server(&mut server, &mut client);

        let status = placement_status(&seeded.root, &seeded.code);
        assert_placement_status(&status);
        assert_eq!(
            status.as_object().expect("placement object").len(),
            PLACEMENT_FIELDS.len(),
            "the original family kept its thirteen fields: {status}"
        );
    }
}
