//! One lagging owner need not imply a long missing global suffix.
use qoredb_goals::{
    canonical::sha256_hex,
    synthesis::{delivery::*, resident::WIDTH},
};
use serde::Serialize;
use serde_json::json;
use std::collections::BTreeSet;

const PLAN: &[u8] = include_bytes!("../../../docs/research/delivery-takeover-protocol.md");
const N: usize = 9;
type Record = Vec<Post<u8>>;

#[derive(Default, Serialize)]
struct Stats {
    cases: usize,
    aligned_available: usize,
    union_available: usize,
    admitted_only_by_union: usize,
    rejected: usize,
    zero_gaps: usize,
    positions_fetched: usize,
    applied_fragments: usize,
    prefix_effects: usize,
    peak_contacts: usize,
    missing_histogram: [usize; N + 1],
}

fn updates(mask: u8, step: usize) -> Vec<(u16, u8)> {
    (0..2)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| (i, step as u8 * 10 + i as u8))
        .collect()
}

struct Trial {
    router: Router,
    owners: Vec<Owner<u8>>,
    records: Vec<Record>,
    full: [Vec<(u64, u8)>; 2],
    missing: BTreeSet<u64>,
    behind: [bool; 2],
    fragments: usize,
}

impl Trial {
    fn run(masks: &[u8; N], lengths: [usize; 2]) -> Self {
        let (mut router, mut owners) = Router::start(2).unwrap();
        let mut records = Vec::new();
        let mut full: [Vec<_>; 2] = Default::default();
        let mut missing = BTreeSet::new();
        let mut fragments = 0;
        for (i, &mask) in masks.iter().enumerate() {
            let step = i + 1;
            let effects = updates(mask, step);
            for &(owner, v) in &effects {
                let j = usize::from(owner);
                full[j].push((step as u64, v));
                if full[j].len() > lengths[j] {
                    missing.insert(step as u64);
                    fragments += 1;
                }
            }
            let batch = router.publish(effects).unwrap();
            for p in &batch {
                let j = usize::from(p.owner());
                if full[j].len() <= lengths[j] {
                    let ack = owners[j].apply(p).unwrap();
                    router.confirm(&ack).unwrap();
                }
            }
            records.push(batch);
        }
        let behind = std::array::from_fn(|i| full[i].len() > lengths[i]);
        Self {
            router,
            owners,
            records,
            full,
            missing,
            fragments,
            behind,
        }
    }

    fn retain(&self) -> Vec<Installed<u8>> {
        self.owners
            .iter()
            .map(|o| self.router.retain(o).unwrap())
            .collect()
    }

    fn check(self, reserved: usize, s: &mut Stats) {
        // Strong aligned control: even allow a free checkpoint immediately
        // before the *first* omission, not just at a fixed cadence.
        let suffix = self.missing.first().map_or(0, |p| N + 1 - *p as usize);
        let aligned = suffix + reserved <= WIDTH;
        let admissible = self.missing.len() + reserved <= WIDTH;
        assert!(admissible || !aligned);
        s.cases += 1;
        s.aligned_available += usize::from(aligned);
        s.zero_gaps += usize::from(self.missing.is_empty());
        s.missing_histogram[self.missing.len()] += 1;
        let parts = self.retain();
        let dir = self.router.directory();
        let grant = self.router.grant();
        let boundary = self.router.fence_off();
        let mut found = BTreeSet::new();
        let result = boundary.remount(dir, parts, reserved, |pos| {
            assert!(found.insert(pos), "position fetched twice");
            self.records.get(pos as usize - 1).cloned()
        });
        assert!(found.is_subset(&self.missing));
        assert_eq!(found.len(), self.missing.len().min(WIDTH - reserved));
        s.peak_contacts = s.peak_contacts.max(found.len());
        s.positions_fetched += found.len();
        if !admissible {
            assert_eq!(result.err().unwrap(), "recovery union exceeded");
            s.rejected += 1;
            return;
        }
        let Recovered {
            mut router,
            mut owners,
            replay,
            mounted_effects,
        } = result.unwrap();
        assert_eq!(found, self.missing);
        assert_eq!(replay.len(), found.len());
        assert_eq!(
            mounted_effects + self.fragments,
            self.full.iter().map(Vec::len).sum::<usize>()
        );
        s.prefix_effects += mounted_effects;
        s.union_available += 1;
        s.admitted_only_by_union += usize::from(!aligned);
        router.permission(true).unwrap();
        let live = router.fence();
        let current = router.grant();
        assert!(owners[0].view(&grant, &live).is_err());
        for (i, owner) in owners.iter().enumerate() {
            assert_eq!(owner.view(&current, &live).is_ok(), !self.behind[i]);
        }
        assert_eq!(replay.iter().map(Vec::len).sum::<usize>(), self.fragments);
        for p in replay.iter().flatten() {
            let ack = owners[usize::from(p.owner())].apply(p).unwrap();
            router.confirm(&ack).unwrap();
            s.applied_fragments += 1;
        }
        assert_eq!(router.grant().exceptions(), 0);
        for (i, o) in owners.iter().enumerate() {
            assert_eq!(o.view(&current, &live).unwrap(), self.full[i]);
        }
    }
}

#[test]
fn independently_installed_prefixes() {
    let mut stopped = Stats::default();
    for mut word in 0..3usize.pow(N as u32) {
        let masks = std::array::from_fn(|_| {
            let mask = 1 + word % 3;
            word /= 3;
            mask as u8
        });
        for lengths in [[0, N], [N, 0]] {
            Trial::run(&masks, lengths).check(0, &mut stopped);
        }
    }
    assert_eq!(stopped.cases, 2 * 3usize.pow(9));
    assert_eq!(stopped.zero_gaps, 2);
    assert_eq!(stopped.rejected, 2 * 2usize.pow(9));
    assert_eq!(stopped.aligned_available, 2 * 3usize.pow(8));
    let mut mixed = Stats::default();
    let masks = [3, 1, 2, 3, 1, 2, 3, 1, 2];
    for a in 0..=6 {
        for b in 0..=6 {
            for reserved in 0..=WIDTH {
                Trial::run(&masks, [a, b]).check(reserved, &mut mixed);
            }
        }
    }
    assert_eq!(mixed.cases, 49 * 9);
    assert!(mixed.applied_fragments > 0 && mixed.rejected > 0 && mixed.admitted_only_by_union > 0);
    println!(
        "\nQOREDB_DELIVERY_REMOUNT {}",
        json!({
            "schema":"qoredb-goals/delivery-remount/v1","protocol_sha256":sha256_hex(PLAN),
            "synthetic":true,"promotion":false,"qualification_evidence":false,
            "deployment_authorized":false,"hardware_timing":false,
            "stopped":stopped,"mixed":mixed
        })
    );
}

#[test]
fn a_single_exception_cannot_bound_recovery() {
    for mask in [[1, 2, 2, 2, 2, 2, 2, 2, 2], [1; N]] {
        let trial = Trial::run(&mask, [0, N]);
        assert_eq!(trial.router.grant().exceptions(), 1);
        assert!(trial.router.checkpoint(&trial.owners).is_err());
        let mut s = Stats::default();
        trial.check(0, &mut s);
        assert_eq!(s.aligned_available, 0);
        assert_eq!(s.union_available, usize::from(mask[1] == 2));
    }
}

#[test]
fn refusal_before_using_incomplete_or_foreign_recovery() {
    for fault in 0..8 {
        let mut trial = Trial::run(&[3; N], [4, 7]);
        let other = Trial::run(&[3; N], [4, 7]);
        let mut parts = trial.retain();
        let mut dir = trial.router.directory();
        match fault {
            0 => {
                parts.pop();
            }
            1 => parts.swap(0, 1),
            2 => parts[0] = other.retain().remove(0),
            3 => dir = other.router.directory(),
            4 => {
                trial.records[5].pop();
            }
            5 => trial.records.swap(4, 6),
            6 => trial.records[7] = other.records[7].clone(),
            _ => {} // one selected position is unreachable
        }
        let failure = trial
            .router
            .fence_off()
            .remount(dir, parts, 0, |pos| {
                if fault == 7 && pos == 5 {
                    return None;
                }
                Some(trial.records[pos as usize - 1].clone())
            })
            .err()
            .unwrap();
        assert_eq!(
            failure,
            match fault {
                0 | 3 => "wrong selection or inventory",
                1 | 2 => "wrong installation",
                4..=6 => "wrong selected record",
                _ => "missing selected position",
            }
        );
    }
}
