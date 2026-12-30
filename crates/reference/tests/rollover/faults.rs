//! Faults after replacement, token challenges, codec boundary and lookup costs.

use super::codec::{CodecError, Ordinal, decode_ordinal, encode_ordinal};
use super::control::{CAP_ORDINAL_MAX, CAP_SLOTS, CappedMap};
use super::directory::{DOMAIN, Pin, RUN_SIZE, Refusal, Store, Token, Work, locate};
use super::format::{Format, Record, Unit};
use super::support::{Checks, early_token, open_verify};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

pub struct FaultResult {
    pub early_lookup: Value,
    pub late_lookup: Value,
    pub beyond: Ordinal,
    pub beyond_bytes_len: usize,
}

pub fn run(
    root: &Path,
    all: &[Record],
    final_store: &mut Store,
    checks: &mut Checks,
    verify_work: &mut Work,
) -> FaultResult {
    let unit0_bytes = fs::read(root.join("units/seg-0.v1")).unwrap();
    let early_token_bytes = early_token().encode();

    // Missing, corrupt and swapped selected files must refuse, not return absence.
    let selected_two = final_store.selector.units[2].clone();
    let two_path = selected_two.path.clone();
    let two_bytes = fs::read(root.join(&two_path)).unwrap();
    assert!(Unit::decode(&two_bytes[..two_bytes.len() - 1]).is_err());
    checks.truncated_unit_refusals += 1;
    let torn = Record {
        seq: Ordinal(0),
        request: "req-torn".to_owned(),
        intent: "torn".to_owned(),
        members: Vec::new(),
    };
    let torn_unit = Unit {
        domain: DOMAIN.to_owned(),
        segment: Ordinal(0),
        format: Format::V2,
        records: vec![torn],
    };
    assert!(torn_unit.encode().is_err());
    checks.torn_transaction_refusals += 1;
    fs::remove_file(root.join(&two_path)).unwrap();
    let mut missing_sel_work = Work::default();
    let mut missing_store = Store::open(root, DOMAIN, &mut missing_sel_work).unwrap();
    assert!(matches!(
        missing_store.read_record(Ordinal(6), &mut missing_sel_work),
        Err(Refusal::MissingSelectedFile(ref path)) if path == &two_path
    ));
    fs::write(root.join(&two_path), &two_bytes).unwrap();
    checks.missing_selected_refusals += 1;

    let selected_three = final_store.selector.units[3].clone();
    let three_path = selected_three.path.clone();
    let three_bytes = fs::read(root.join(&three_path)).unwrap();
    let mut corrupt_bytes = three_bytes.clone();
    let last = corrupt_bytes.len() - 1;
    corrupt_bytes[last] ^= 0x01;
    fs::write(root.join(&three_path), &corrupt_bytes).unwrap();
    let mut corrupt_sel_work = Work::default();
    let mut corrupt_store = Store::open(root, DOMAIN, &mut corrupt_sel_work).unwrap();
    assert!(matches!(
        corrupt_store.read_record(Ordinal(9), &mut corrupt_sel_work),
        Err(Refusal::DigestMismatch)
    ));
    fs::write(root.join(&three_path), &three_bytes).unwrap();
    checks.corrupt_selected_refusals += 1;

    fs::write(root.join(&two_path), &unit0_bytes).unwrap();
    let mut swapped_sel_work = Work::default();
    let mut swapped_store = Store::open(root, DOMAIN, &mut swapped_sel_work).unwrap();
    assert!(matches!(
        swapped_store.read_record(Ordinal(6), &mut swapped_sel_work),
        Err(Refusal::DigestMismatch)
    ));
    fs::write(root.join(&two_path), &two_bytes).unwrap();
    checks.swapped_selected_refusals += 1;

    let mut restore_work = Work::default();
    let restored = open_verify(root, all, checks, &mut restore_work);
    assert_eq!(restored.revision, 5);
    verify_work.add(&restore_work);
    checks.restarts += 1;

    // Token continuity, stale/foreign/malformed challenges and caught-up end.
    assert_eq!(early_token().encode(), early_token_bytes);
    assert_eq!(Token::decode(&early_token_bytes).unwrap(), early_token());
    let head = final_store.head();
    let mut token_work = Work::default();
    let stale = Token {
        domain: DOMAIN.to_owned(),
        next_seq: head.checked_add(1).unwrap(),
    };
    assert!(matches!(
        final_store.resume(&stale, &mut token_work),
        Err(Refusal::StaleToken)
    ));
    checks.stale_token_refusals += 1;
    let foreign = Token {
        domain: "foreign-domain".to_owned(),
        next_seq: Ordinal(1),
    };
    assert!(matches!(
        final_store.resume(&foreign, &mut token_work),
        Err(Refusal::ForeignToken)
    ));
    checks.foreign_token_refusals += 1;
    let foreign_pin = Pin {
        domain: "foreign-domain".to_owned(),
        through: Ordinal(1),
    };
    assert!(matches!(
        final_store.view_through(&foreign_pin, &mut token_work),
        Err(Refusal::ForeignToken)
    ));
    checks.foreign_token_refusals += 1;
    let caught_up = Token {
        domain: DOMAIN.to_owned(),
        next_seq: head,
    };
    let (empty, next) = final_store.resume(&caught_up, &mut token_work).unwrap();
    assert!(empty.is_empty());
    assert_eq!(next.next_seq, head);
    checks.caught_up_tokens += 1;

    let mut trailing = early_token_bytes.clone();
    trailing.push(0);
    assert!(matches!(Token::decode(&trailing), Err(Refusal::BadToken)));
    let mut noncanonical = early_token_bytes.clone();
    noncanonical.pop();
    noncanonical.extend_from_slice(&[0x81, 0x00]);
    assert!(matches!(
        Token::decode(&noncanonical),
        Err(Refusal::Codec(CodecError::NonCanonical))
    ));
    checks.malformed_token_refusals += 2;

    // Variable-width carries, canonical decoding, ordering and artificial u64 boundary.
    let beyond = Ordinal(u64::MAX as u128 + 1);
    let beyond_bytes = encode_ordinal(beyond);
    assert_eq!(decode_ordinal(&beyond_bytes).unwrap(), beyond);
    assert_eq!(beyond_bytes.len(), 10);
    assert!(Ordinal(u64::MAX as u128) < beyond);
    assert_eq!(encode_ordinal(Ordinal(127)).len(), 1);
    assert_eq!(encode_ordinal(Ordinal(128)).len(), 2);
    assert_eq!(encode_ordinal(Ordinal(16383)).len(), 2);
    assert_eq!(encode_ordinal(Ordinal(16384)).len(), 3);
    assert!(
        decode_ordinal(&encode_ordinal(Ordinal(127))).unwrap()
            < decode_ordinal(&encode_ordinal(Ordinal(128))).unwrap()
    );
    assert!(
        decode_ordinal(&encode_ordinal(Ordinal(16383))).unwrap()
            < decode_ordinal(&encode_ordinal(Ordinal(16384))).unwrap()
    );
    assert!(matches!(
        decode_ordinal(&[0x80, 0x00]),
        Err(CodecError::NonCanonical)
    ));
    assert!(matches!(
        decode_ordinal(&[0xff; 19]),
        Err(CodecError::Overflow)
    ));
    assert!(Ordinal(u128::MAX).checked_mul(RUN_SIZE).is_none());
    let far_seq = Ordinal(beyond.0 * RUN_SIZE + 1);
    let (segment, slot) = locate(far_seq);
    assert_eq!(segment, beyond);
    assert_eq!(slot, 1);
    let boundary_token = Token {
        domain: DOMAIN.to_owned(),
        next_seq: beyond,
    };
    assert_eq!(
        Token::decode(&boundary_token.encode()).unwrap(),
        boundary_token
    );
    let mut boundary_work = Work::default();
    assert!(matches!(
        final_store.resume(&boundary_token, &mut boundary_work),
        Err(Refusal::StaleToken)
    ));
    checks.beyond_u64_checks += 4;

    // Fixed-width capped map control versus growing directory.
    let mut capped = CappedMap::new();
    for segment in 0..CAP_SLOTS as u128 {
        capped.insert(Ordinal(segment), segment as u8).unwrap();
    }
    assert_eq!(capped.encode().len(), CappedMap::fixed_bytes());
    assert_eq!(
        capped.insert(Ordinal(CAP_SLOTS as u128), 9),
        Err(Refusal::FixedCapacityFull)
    );
    checks.capped_full_refusals += 1;
    let mut capped_alias = CappedMap::new();
    assert_eq!(
        capped_alias.insert(Ordinal(CAP_ORDINAL_MAX + 1), 0),
        Err(Refusal::FixedOrdinalAlias)
    );
    assert_eq!(
        capped_alias.insert(beyond, 0),
        Err(Refusal::FixedOrdinalAlias)
    );
    checks.capped_alias_refusals += 2;

    // Hidden request-ID access costs: early and late lookup from cold files.
    let mut early_lookup_work = Work::default();
    let mut early_store = Store::open(root, DOMAIN, &mut early_lookup_work).unwrap();
    let early_record = early_store
        .lookup_request("req-0000", "create-a-base", &mut early_lookup_work)
        .unwrap();
    assert_eq!(early_record, all[0]);
    let early_lookup = json!({
        "selector_reads": early_lookup_work.selector_reads,
        "unit_reads": early_lookup_work.unit_reads,
        "unit_bytes_read": early_lookup_work.unit_bytes_read,
        "records_decoded": early_lookup_work.records_decoded,
        "request_lookups": early_lookup_work.request_lookups
    });
    let mut late_lookup_work = Work::default();
    let mut late_store = Store::open(root, DOMAIN, &mut late_lookup_work).unwrap();
    let late_record = late_store
        .lookup_request("req-0011", "update-f-two", &mut late_lookup_work)
        .unwrap();
    assert_eq!(late_record, all[11]);
    let late_lookup = json!({
        "selector_reads": late_lookup_work.selector_reads,
        "unit_reads": late_lookup_work.unit_reads,
        "unit_bytes_read": late_lookup_work.unit_bytes_read,
        "records_decoded": late_lookup_work.records_decoded,
        "request_lookups": late_lookup_work.request_lookups
    });
    verify_work.add(&early_lookup_work);
    verify_work.add(&late_lookup_work);

    let beyond_bytes_len = beyond_bytes.len();
    FaultResult {
        early_lookup,
        late_lookup,
        beyond,
        beyond_bytes_len,
    }
}
