//! Late targets, delayed receipts and exact gaps in ordered owner streams.
use qoredb_goals::{canonical::sha256_hex, synthesis::delivery::*};
use serde::Serialize;
use serde_json::json;
use std::rc::Rc;

#[path = "delivery/failures.rs"]
mod failures;

const PLAN: &[u8] = include_bytes!("../../../docs/research/selective-delivery-protocol.md");
const P: usize = 3;
const STEPS: usize = 4;

// Independent persistent directory. Grant its root and path to the
// control for free here; the cost comparison pays for both.
enum Directory {
    Leaf(u64),
    Branch(Rc<Self>, Rc<Self>),
}

impl Directory {
    fn empty() -> Rc<Self> {
        let zero = Rc::new(Self::Leaf(0));
        let pair = Rc::new(Self::Branch(zero.clone(), zero));
        Rc::new(Self::Branch(pair.clone(), pair))
    }

    fn advance(self: &Rc<Self>, start: usize, span: usize, mask: u8, position: u64) -> Rc<Self> {
        if (mask >> start) & ((1 << span) - 1) == 0 {
            return self.clone();
        }
        match &**self {
            Self::Leaf(_) => Rc::new(Self::Leaf(position)),
            Self::Branch(l, r) => Rc::new(Self::Branch(
                l.advance(start, span / 2, mask, position),
                r.advance(start + span / 2, span / 2, mask, position),
            )),
        }
    }

    fn get(&self, key: usize, span: usize) -> u64 {
        match self {
            Self::Leaf(pos) => *pos,
            Self::Branch(l, _) if key < span / 2 => l.get(key, span / 2),
            Self::Branch(_, r) => r.get(key - span / 2, span / 2),
        }
    }
}

#[derive(Default, Serialize)]
struct Counts {
    histories: u64,
    combinations: u64,
    owner_reads: u64,
    permitted: u64,
    missing: u64,
    ready_without_return: u64,
    idle: u64,
    all_ready: u64,
    stalled_but_other_ready: u64,
    exceptions: u64,
    stale_returns: u64,
    required_updates: u64,
    full_deliveries: u64,
}

#[derive(Clone, Copy)]
struct Progress {
    installed: usize,
    confirmed: usize,
}

fn choices(n: usize) -> Vec<Progress> {
    (0..=n)
        .flat_map(|installed| {
            (0..=installed).map(move |confirmed| Progress {
                installed,
                confirmed,
            })
        })
        .collect()
}

fn effects(mask: u8, pos: usize) -> Vec<(u16, u8)> {
    (0..P)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| (i as u16, (10 * pos + i) as u8))
        .collect()
}

struct Schedule {
    decisions: [Vec<(u16, u8)>; STEPS],
    directory: Rc<Directory>,
    expected: [Vec<(u64, u8)>; P],
}

impl Schedule {
    fn new(mut rank: usize) -> Self {
        let mut directory = Directory::empty();
        let mut expected: [Vec<_>; P] = Default::default();
        let decisions = std::array::from_fn(|step| {
            let mask = (rank % 7 + 1) as u8;
            rank /= 7;
            let pos = step + 1;
            let parent = directory.clone();
            directory = parent.advance(0, 4, mask, pos as u64);
            // Full ordered fanout tests relevance at every destination.
            for (i, view) in expected.iter_mut().enumerate() {
                assert_eq!(parent.get(i, 4), view.last().map_or(0, |&(p, _)| p));
                if (mask >> i) % 2 == 1 {
                    view.push((pos as u64, (10 * pos + i) as u8));
                }
                assert_eq!(directory.get(i, 4), view.last().map_or(0, |v| v.0));
            }
            effects(mask, pos)
        });
        Self {
            decisions,
            directory,
            expected,
        }
    }

    fn check(&self, progress: [Progress; P], c: &mut Counts) {
        let (mut router, mut owners) = Router::start(P).unwrap();
        let mut sent = [0; P];
        let mut returns = vec![];
        for step in &self.decisions {
            for post in router.publish(step.clone()).unwrap() {
                let i = usize::from(post.owner());
                sent[i] += 1;
                if sent[i] <= progress[i].installed {
                    let receipt = owners[i].apply(&post).unwrap();
                    if sent[i] == progress[i].confirmed {
                        returns.push((i, receipt));
                    }
                }
            }
        }
        for (i, receipt) in returns.into_iter().rev() {
            let expected = progress[i].confirmed == sent[i];
            assert_eq!(router.confirm(&receipt).unwrap(), expected);
            c.stale_returns += u64::from(!expected);
        }
        let grant = router.grant();
        let fence = router.fence();
        let outstanding = (0..P)
            .filter(|&i| progress[i].confirmed < self.expected[i].len())
            .count();
        assert_eq!(grant.exceptions(), outstanding);
        c.exceptions += outstanding as u64;
        let mut hits = 0;
        for i in 0..P {
            let local = &owners[i];
            let expected = &self.expected[i];
            let want = expected.len() == progress[i].installed;
            let last = expected[..progress[i].installed].last().map_or(0, |p| p.0);
            assert_eq!(self.directory.get(i, 4) == last, want);
            let marker = router.marker(i as u16).unwrap();
            let observed = local.view(&grant, &fence);
            let marked = local.marked(&marker, &fence);
            assert_eq!(observed.is_ok(), want);
            assert_eq!(marked.is_ok(), want);
            if want {
                assert_eq!(observed.unwrap(), expected);
                assert_eq!(marked.unwrap(), expected);
                hits += 1;
                c.permitted += 1;
                c.idle += u64::from(expected.is_empty());
                c.ready_without_return += u64::from(progress[i].confirmed < expected.len());
            } else {
                c.missing += 1;
            }
            c.owner_reads += 1;
        }
        c.all_ready += u64::from(hits == P);
        c.stalled_but_other_ready += u64::from((1..P).contains(&hits));
        c.combinations += 1;
    }
}

#[test]
fn distinguish_every_legal_application_and_confirmation_prefix() {
    let mut c = Counts::default();
    let mut expected = 0;
    for rank in 0..7usize.pow(STEPS as u32) {
        let plan = Schedule::new(rank);
        c.histories += 1;
        c.required_updates += plan.decisions.iter().map(|v| v.len() as u64).sum::<u64>();
        c.full_deliveries += (P * STEPS) as u64;
        let count = plan.expected.each_ref().map(|v| v.len() as u64);
        expected += count.iter().map(|n| (n + 1) * (n + 2) / 2).product::<u64>();
        let [a, b, d] = plan.expected.each_ref().map(|v| choices(v.len()));
        for &x in &a {
            for &y in &b {
                for &z in &d {
                    plan.check([x, y, z], &mut c);
                }
            }
        }
    }
    assert_eq!(c.combinations, expected);
    assert_eq!(c.owner_reads, c.combinations * P as u64);
    assert_eq!(c.owner_reads, c.permitted + c.missing);
    assert_eq!(c.histories, 2401);
    assert_eq!(c.required_updates, 3 * 4 * 4 * 7u64.pow(3));
    assert!(c.idle > 0 && c.ready_without_return > 0 && c.stale_returns > 0);
    assert!(c.missing > 0 && c.all_ready > 0 && c.stalled_but_other_ready > 0);
    let recovery = failures::restarts();
    println!(
        "\nQOREDB_DELIVERY_CUTS {}",
        json!({
            "schema":"qoredb-goals/delivery-cuts/v1","protocol_sha256":sha256_hex(PLAN),
            "synthetic":true,"qualification_evidence":false,"promotion":false,
            "deployment_authorized":false,"hardware_timing":false,
            "counts":c,"recovery":recovery
        })
    );
}
