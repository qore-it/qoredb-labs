//! Deterministic ten-window D048-shaped fixture with 472-byte ASCII Put texts.

use crate::canonical::{digest_of, sha256_hex};
use crate::convergence::finite::evidence::{Document, Hop, Inputs, SCHEMA, Window};
use std::collections::BTreeMap;

const PADS: [&str; 8] = [
    "padword00000001",
    "padword00000002",
    "padword00000003",
    "padword00000004",
    "padword00000005",
    "padword00000006",
    "padword00000007",
    "padword00000008",
];
const SHARED: &str = "sharedtermalpha";
const RED: &str = "redquerytermone";
const WEST: &str = "westquerytermxx";
const BLUE: &str = "bluequerytermxx";
const TAIL: &str = "tailterm";

fn build_text(shape: usize, ordinal: usize, request: usize, write: usize) -> String {
    let sequence = shape * 100_000 + ordinal * 1_000 + request * 10 + write;
    let mut tokens: Vec<&str> = Vec::with_capacity(30);
    tokens.push(SHARED);
    if sequence.is_multiple_of(3) {
        tokens.push(SHARED);
    } else if sequence % 3 == 1 {
        tokens.push(RED);
    } else {
        tokens.push(WEST);
    }
    if sequence.is_multiple_of(4) {
        tokens.push(BLUE);
    }
    while tokens.len() < 29 {
        let slot = tokens.len();
        tokens.push(PADS[(sequence + slot * 3) % PADS.len()]);
    }
    tokens.push(TAIL);
    let text = tokens.join(" ");
    assert_eq!(text.len(), 472);
    text
}

pub(crate) fn fixture() -> (Inputs, Vec<Vec<Document>>) {
    let mut windows = Vec::new();
    let mut all_docs = Vec::new();
    let names = ["Open", "Guarded", "Reply", "Abandon"];
    let counts = [3usize, 3, 3, 1];
    for (shape_index, (name, window_count)) in names.iter().zip(counts).enumerate() {
        let mut previous: BTreeMap<(usize, usize), String> = BTreeMap::new();
        let mut next_key = 0u8;
        for ordinal in 0..window_count {
            let mut docs = Vec::new();
            let mut current = BTreeMap::new();
            let first_request = if *name == "Guarded" && ordinal > 0 {
                3
            } else {
                0
            };
            for request in first_request..8 {
                let position = u64::try_from(ordinal * 8 + request + 1).expect("position");
                for write in 0..4 {
                    let key = next_key;
                    next_key += 1;
                    let text = if *name == "Reply" && ordinal > 0 && request == 0 && write == 0 {
                        previous
                            .get(&(request, write))
                            .cloned()
                            .unwrap_or_else(|| build_text(shape_index, ordinal, request, write))
                    } else {
                        build_text(shape_index, ordinal, request, write)
                    };
                    current.insert((request, write), text.clone());
                    docs.push(Document {
                        key,
                        position,
                        ordinal: write,
                        text,
                    });
                }
            }
            previous = current;
            let useful = u64::try_from(docs.len()).expect("bounded") * 472;
            let record = digest_of(&docs).expect("document digest");
            windows.push(Window {
                shape: (*name).to_string(),
                ordinal,
                record_sha256: record,
                record_bytes: useful,
                useful_bytes: useful,
                committed: u64::try_from(docs.len()).expect("bounded"),
                probes: 0,
                steps: vec![Hop {
                    kind: "Committed".to_string(),
                    request: 8,
                    response: u64::try_from(docs.len()).expect("bounded"),
                    withheld: 0,
                    local: 0,
                }],
            });
            all_docs.push(docs);
        }
    }
    let inputs = Inputs {
        schema: SCHEMA.to_string(),
        qualification_evidence: false,
        file_sha256: sha256_hex(b"fixture-file"),
        wave_sha256: sha256_hex(b"fixture-wave"),
        file_binary_sha256: sha256_hex(b"fixture-file-binary"),
        wave_binary_sha256: sha256_hex(b"fixture-wave-binary"),
        domain: [7; 16],
        physical_files: 1,
        gap_restored: 0,
        gap_refused: 0,
        local_best_ns: 0,
        windows,
    };
    (inputs, all_docs)
}
