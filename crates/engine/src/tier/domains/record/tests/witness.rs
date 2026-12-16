use super::*;

fn hashes(record: &Record) -> [Option<[u8; 32]>; SLOTS] {
    std::array::from_fn(|slot| (record.active & (1 << slot) != 0).then(|| [slot as u8 + 1; HASH]))
}

fn active_slots(record: &Record) -> Vec<usize> {
    (0..SLOTS)
        .filter(|slot| record.active & (1 << slot) != 0)
        .collect()
}

#[test]
fn every_width_round_trips_its_witness() {
    for n in 4..=6 {
        for lens in [&[1usize][..], &[5, 700, 3], &[4096, 64, 1, 22, 900]] {
            let record = routed(n, lens);
            let all = hashes(&record);
            let raw = witnesses(&record, &all, &ROOT).expect("witnesses");
            assert_eq!(raw.len(), 40 + HASH * active_slots(&record).len());
            assert_eq!(&raw[..4], WITNESS_MAGIC);
            assert_eq!(parse_witnesses(&raw, &record, &ROOT).expect("parse"), all);
            for slot in active_slots(&record) {
                let mut partial = all;
                partial[slot] = None;
                assert!(witnesses(&record, &partial, &ROOT).is_err());
            }
        }
    }
}

#[test]
fn witness_identity_is_bound_to_root_record_and_bytes() {
    let record = routed(5, &[64, 128, 3]);
    let all = hashes(&record);
    let raw = witnesses(&record, &all, &ROOT).expect("witnesses");
    assert!(parse_witnesses(&raw, &record, &[8; 32]).is_err());
    let other = routed(5, &[64, 128, 4]);
    assert!(parse_witnesses(&raw, &other, &ROOT).is_err());
    for at in 0..raw.len() {
        let mut damaged = raw.clone();
        damaged[at] ^= 0x80;
        assert!(parse_witnesses(&damaged, &record, &ROOT).is_err(), "{at}");
    }
    assert!(parse_witnesses(&raw[..raw.len() - 1], &record, &ROOT).is_err());
}

#[test]
fn forged_witness_shapes_are_rejected() {
    let record = routed(4, &[40, 900, 7]);
    let all = hashes(&record);
    let raw = witnesses(&record, &all, &ROOT).expect("witnesses");
    let body = |mask: u16, bytes: &[u8]| {
        let mut out = Vec::new();
        out.extend_from_slice(WITNESS_MAGIC);
        out.extend_from_slice(&mask.to_be_bytes());
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(bytes);
        out.extend_from_slice(&witness_tag(&record, &ROOT, &out));
        out
    };
    let occupied = active_slots(&record);
    let strip = |mask: u16| -> Vec<u8> {
        (0..SLOTS)
            .filter(|slot| mask & (1 << slot) != 0)
            .flat_map(|slot| [slot as u8 + 1; HASH])
            .collect()
    };
    let full = occupied
        .iter()
        .fold(0u16, |mask, slot| mask | (1u16 << slot));
    assert!(parse_witnesses(&body(full, &strip(full)), &record, &ROOT).is_ok());
    // A slot with no file, a slot outside twelve, and an empty witness.
    let absent = (0..SLOTS)
        .find(|slot| full & (1u16 << slot) == 0)
        .expect("unused slot");
    for mask in [
        full | (1u16 << absent),
        full | (1u16 << 12),
        full & (full - 1),
        0,
    ] {
        assert!(parse_witnesses(&body(mask, &strip(mask)), &record, &ROOT).is_err());
    }
    // Reserved bytes stay zero.
    let mut reserved = raw.clone();
    reserved[6] = 1;
    assert!(parse_witnesses(&reserved, &record, &ROOT).is_err());
    let mut reserved = raw.clone();
    reserved[7] = 1;
    assert!(parse_witnesses(&reserved, &record, &ROOT).is_err());
    // Claims about unborn slots are refused before they are written.
    let mut unborn = [None; SLOTS];
    unborn[12 - 1] = Some([9; HASH]);
    assert!(witnesses(&record, &unborn, &ROOT).is_err());
    let mut absent_witness = [None; SLOTS];
    absent_witness[absent] = Some([9; HASH]);
    assert!(witnesses(&record, &absent_witness, &ROOT).is_err());
    assert!(witnesses(&record, &[None; SLOTS], &ROOT).is_err());
    // A witness of a different record generation does not transplant.
    let later = routed(4, &[40, 900, 8]);
    assert!(parse_witnesses(&raw, &later, &ROOT).is_err());
}
