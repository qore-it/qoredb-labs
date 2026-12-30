use super::{format::Record, schema::Token, tree::TreeWork, tree_ops::TreeStore};
use serde_json::{Value, json};

pub fn check_pages(store: &TreeStore, raw: &[u8], all: &[Record], work: &mut TreeWork) -> Value {
    let mut cursor = Token::decode(raw).unwrap();
    let mut count = 0;
    let mut largest = 0;
    let mut pages = 0;
    assert_eq!(cursor.next_seq.0, 1);
    while cursor.next_seq < store.head() {
        let before = work.unit_reads;
        let (batch, next) = store.resume(&cursor, work).unwrap();
        assert_eq!(work.unit_reads - before, 1);
        let start = usize::try_from(cursor.next_seq.0).unwrap();
        let end = usize::try_from(next.next_seq.0).unwrap();
        assert!(!batch.is_empty());
        assert_eq!(batch, all[start..end]);
        count += batch.len();
        largest = largest.max(batch.len());
        pages += 1;
        cursor = Token::decode(&next.encode()).unwrap();
    }
    assert_eq!(cursor.next_seq, store.head());
    assert_eq!((count, pages, largest), (770, 257, 3));
    json!({"saved_after":1,"records":count,"pages":pages,"most_per_page":largest})
}

pub fn scan_json(work: &TreeWork) -> Value {
    json!({
        "segments_scanned": work.scanned_segments,
        "records_scanned": work.scanned_records,
        "root_reads": work.root_reads,
        "root_bytes_read": work.root_bytes_read,
        "node_reads": work.node_reads,
        "node_bytes_read": work.node_bytes_read,
        "unit_reads": work.unit_reads,
        "unit_bytes_read": work.unit_bytes_read,
        "path_steps": work.path_steps,
        "request_lookups": work.request_lookups,
        "total_file_reads": work.root_reads + work.node_reads + work.unit_reads,
        "total_bytes_read": work.root_bytes_read + work.node_bytes_read + work.unit_bytes_read
    })
}
