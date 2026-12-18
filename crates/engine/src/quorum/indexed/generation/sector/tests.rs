use super::*;
use std::{fs, os::unix::fs::FileExt};

fn fixture(k: usize) -> (tempfile::TempDir, Files, Vec<u8>) {
    let s = super::super::tests::history();
    let source = s.canonical().unwrap();
    let b = pack(s.config.domain, k, 9, &source).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    for (i, v) in b.packs.iter().enumerate() {
        fs::write(tmp.path().join(format!("{i}.pack")), v).unwrap();
    }
    for i in 0..3 {
        fs::write(tmp.path().join(format!("{i}.keys")), &b.routes).unwrap();
        fs::write(tmp.path().join(format!("{i}.root")), &b.root).unwrap();
    }
    (tmp, b, source)
}

fn choice(k: usize, digest: &str) -> Choice<'_> {
    Choice {
        domain: StoreId([5; 16]),
        k,
        epoch: 9,
        positions: 24,
        root_sha256: digest,
    }
}

#[test]
fn every_basis_restores_the_exact_source_and_temporal_route() {
    for k in [2, 3] {
        let (tmp, b, source) = fixture(k);
        let pin = hash(&b.root);
        for omitted in 0u8..1 << (k + 2) {
            let result = choice(k, &pin).acquire(tmp.path(), omitted, false);
            if omitted.count_ones() > 2 {
                assert!(result.is_err());
                continue;
            }
            let (live, bytes) = result.unwrap();
            assert_eq!(source, bytes);
            for mode in [Access::Sector, Access::Page] {
                let mut trial = live.start(mode).unwrap();
                let first = trial
                    .version(VersionId {
                        transaction: 1,
                        ordinal: 2,
                    })
                    .unwrap();
                assert_eq!(
                    trial.point(2, 1, Select::Latest).unwrap(),
                    Some(first.clone())
                );
                assert_eq!(trial.point(2, 1, Select::Effective(19)).unwrap(), None);
                assert_eq!(
                    trial
                        .point(2, 24, Select::Effective(20))
                        .unwrap()
                        .unwrap()
                        .id
                        .transaction,
                    19
                );
                assert_eq!(
                    trial
                        .point(2, 24, Select::Latest)
                        .unwrap()
                        .unwrap()
                        .id
                        .transaction,
                    22
                );
                assert_eq!(trial.point(70, 24, Select::Latest).unwrap(), None);
                assert!(trial.point(2, 25, Select::Latest).is_err());
                for transaction in [0, 5, 7, 8, 25] {
                    assert!(
                        trial
                            .version(VersionId {
                                transaction,
                                ordinal: 0
                            })
                            .is_err()
                    );
                }
                assert!(
                    trial
                        .version(VersionId {
                            transaction: 1,
                            ordinal: 4
                        })
                        .is_err()
                );
                let bill = trial.finish().unwrap();
                assert_eq!(bill.routes, 4);
                assert_eq!(
                    bill.missing_bytes,
                    u64::from(omitted.count_ones()) * b.packs[0].len() as u64
                );
                assert_eq!(
                    bill.scrub_bytes + bill.missing_bytes + 512 * bill.credited_sectors,
                    ((k + 2) * b.packs[0].len()) as u64
                );
                if omitted == 0 {
                    assert_eq!(bill.cached_sectors, 3);
                }
                if mode == Access::Page {
                    assert_eq!(bill.credited_sectors, 0);
                }
            }
        }
    }
}

#[test]
fn only_the_chosen_history_and_sector_can_be_used() {
    let (tmp, b, _) = fixture(3);
    let pin = hash(&b.root);
    for i in 0..5 {
        let mut s = choice(3, &pin);
        match i {
            0 => s.domain = StoreId([0; 16]),
            1 => s.k = 2,
            2 => s.epoch += 1,
            3 => s.positions = 16,
            _ => s.root_sha256 = "",
        }
        assert!(s.acquire(tmp.path(), 0, false).is_err());
    }
    let h = &b.root[..HEAD];
    let mut v: Sector = b.packs[0][..N].try_into().unwrap();
    verify(h, &label(1, 0), &v).unwrap();
    assert!(verify(h, &label(2, 0), &v).is_err());
    assert!(verify(h, &label(1, 1), &v).is_err());
    v[0] ^= 1;
    assert!(verify(h, &label(1, 0), &v).is_err());
    let route = b.routes[..N].try_into().unwrap();
    assert!(verify(h, &[b'r', 2], &route).is_err());
}

#[test]
fn resealed_negative_bitmap_or_changed_visibility_is_not_a_route() {
    let (tmp, b, _) = fixture(3);
    for at in [HEAD, INDEX] {
        let mut root = b.root.clone();
        root[at] ^= if at == HEAD { 1 } else { 8 };
        fs::write(tmp.path().join("0.root"), &root).unwrap();
        assert!(
            choice(3, &hash(&root))
                .acquire(tmp.path(), 0, false)
                .is_err()
        );
    }
}

#[test]
fn rejects_an_oversize_route_and_mixed_bases_before_encoding() {
    let mut s = super::super::tests::history();
    s.history[1].0.base.cut.commitment = "00".repeat(32);
    assert!(pack(s.config.domain, 2, 9, &s.canonical().unwrap()).is_err());
    let mut s = super::super::tests::history();
    let (mut t, mut d) = s.history[0].clone();
    s.history.clear();
    for slot in 1..=72 {
        t.id = slot;
        d.receipt.sequence = slot;
        s.history.push((t.clone(), d));
        if slot == 64 {
            assert!(pack(s.config.domain, 2, 9, &s.canonical().unwrap()).is_ok());
        }
    }
    assert!(pack(s.config.domain, 2, 9, &s.canonical().unwrap()).is_err());
}

#[test]
fn changing_the_route_or_pack_revokes_old_credit_and_never_proves_absence() {
    for file in ["0.keys", "0.pack"] {
        let (tmp, b, _) = fixture(2);
        let pin = hash(&b.root);
        let s = choice(2, &pin);
        let (a, _) = s.acquire(tmp.path(), 0, false).unwrap();
        let mut pass = a.start(Access::Sector).unwrap();
        pass.point(0, 1, Select::Latest).unwrap().unwrap();
        let f = fs::OpenOptions::new()
            .write(true)
            .open(tmp.path().join(file))
            .unwrap();
        f.write_all_at(&[0], 0).unwrap();
        f.set_modified(std::time::SystemTime::UNIX_EPOCH).unwrap();
        assert!(pass.point(70, 24, Select::Latest).is_err());
        assert!(pass.finish().is_err());
        assert!(s.acquire(tmp.path(), 0, false).is_err());
        let (other, _) = s.acquire(tmp.path(), 1, false).unwrap();
        let mut fresh = other.start(Access::Sector).unwrap();
        fresh.point(0, 1, Select::Latest).unwrap().unwrap();
        assert_eq!(fresh.finish().unwrap().cached_sectors, 0);
    }
}
