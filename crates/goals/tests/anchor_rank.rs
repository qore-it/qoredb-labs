//! Two buckets, three voters, one site lost. No election or device model.
use qoredb_goals::{canonical::sha256_hex, synthesis::resident::WIDTH};
use serde::Serialize;
use serde_json::json;

const PLAN: &[u8] = include_bytes!("../../../docs/research/anchor-rank-protocol.md");
const PAIRS: [[usize; 2]; 3] = [[0, 1], [1, 2], [0, 2]];
type Frontier = [usize; 3];
type Oracle = [Option<Tag>; 2];

// Unique symbolic page identity: the value for each bucket is
// determined by this proposal. A smaller attempt at the SAME height
// may have lost, even if a physical cell and a descriptor remain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
struct Tag {
    height: u8,
    attempt: u8,
    buckets: u8,
}

impl Tag {
    fn new(height: u8, buckets: u8) -> Self {
        Self {
            height,
            attempt: 2 * height,
            buckets,
        }
    }

    fn affects(self, key: usize) -> bool {
        self.buckets & (1 << key) != 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Cell {
    #[default]
    Empty,
    Page(usize, Tag),
    Damaged,
}

#[derive(Clone, Copy, Default)]
struct Site {
    cells: [[Cell; 2]; 2],
    descriptor: [Option<Tag>; 5],
}

impl Site {
    fn current(&self, high: usize, key: usize) -> Result<Option<(usize, Tag)>, &'static str> {
        let mut newest = None;
        for (index, &cell) in self.cells[key].iter().enumerate() {
            match cell {
                Cell::Damaged => return Err("damaged address"),
                Cell::Page(rank, tag) if rank <= high => {
                    let selected = self.descriptor[rank].ok_or("missing descriptor")?;
                    if selected != tag {
                        continue;
                    }
                    if newest.is_none_or(|(_, old): (_, Tag)| tag.height > old.height) {
                        newest = Some((index, tag));
                    }
                }
                _ => {}
            }
        }
        Ok(newest)
    }

    fn stage(&mut self, high: usize, tag: Tag, written: u8, descriptor: bool) {
        let rank = high + 1;
        for key in 0..2 {
            if tag.affects(key) && written & (1 << key) != 0 {
                let preserve = self.current(high, key).unwrap();
                let slot = preserve.map_or(0, |(slot, _)| slot ^ 1);
                self.cells[key][slot] = Cell::Page(rank, tag);
                assert_eq!(self.current(high, key).unwrap(), preserve);
            }
        }
        if descriptor {
            self.descriptor[rank] = Some(tag);
        }
    }

    fn ready(&self, high: usize, tag: Tag) -> bool {
        let rank = high + 1;
        self.descriptor[rank] == Some(tag)
            && (0..2).all(|k| !tag.affects(k) || self.cells[k].contains(&Cell::Page(rank, tag)))
    }
}

#[derive(Default, Clone, Copy)]
struct Installation {
    sites: [Site; 3],
    high: Frontier,
}

impl Installation {
    fn stage(&mut self, site: usize, tag: Tag, mask: u8, descriptor: bool) {
        self.sites[site].stage(self.high[site], tag, mask, descriptor);
    }

    fn read(&self, pair: [usize; 2], key: usize) -> Result<Option<Tag>, &'static str> {
        let [a, b] = pair.map(|id| self.sites[id].current(self.high[id], key));
        let (a, b) = (a?.map(|(_, tag)| tag), b?.map(|(_, tag)| tag));
        if let (Some(x), Some(y)) = (a, b)
            && x.height == y.height
            && x != y
        {
            return Err("split replies");
        }
        Ok(a.into_iter().chain(b).max_by_key(|t| t.height))
    }

    // Receipts are genuine observations, not inferred from staged bytes.
    fn selected(&self, pair: [usize; 2], tag: Tag, proof: Proof) -> Option<Self> {
        if !pair.iter().all(|&s| {
            self.sites[s].ready(self.high[s], tag)
                && proof.voted[s] == Some(tag)
                && proof.applied[s] == Some(tag)
        }) {
            return None;
        }
        let mut next = *self;
        for s in pair {
            next.high[s] += 1;
        }
        Some(next)
    }

    fn assert_reads(&self, oracle: Oracle) -> u64 {
        for pair in PAIRS {
            for (key, want) in oracle.iter().enumerate() {
                assert_eq!(self.read(pair, key), Ok(*want));
            }
        }
        6
    }
}

#[derive(Clone, Copy, Default)]
struct Proof {
    voted: [Option<Tag>; 3],
    applied: [Option<Tag>; 3],
}

fn select(state: &mut Installation, pair: [usize; 2], tag: Tag) {
    let mut proof = Proof::default();
    for i in pair {
        state.stage(i, tag, 3, true);
        proof.voted[i] = Some(tag);
    }
    for i in pair {
        proof.applied[i] = Some(tag);
    }
    *state = state.selected(pair, tag, proof).unwrap();
}

fn advance(oracle: &mut Oracle, tag: Tag) {
    for (key, page) in oracle.iter_mut().enumerate() {
        if tag.affects(key) {
            *page = Some(tag);
        }
    }
}

#[derive(Default, Serialize)]
struct Counts {
    schedules: u64,
    rivals: u64,
    selected_group_reads: u64,
    successors: u64,
    interruptions: u64,
    prior_reads: u64,
    one_vote_visible: u64,
    both_votes_visible: u64,
    no_vote_visible: u64,
    one_application: u64,
    matching_applications: u64,
    successor_reads: u64,
}

fn interrupt(base: Installation, pair: [usize; 2], tag: Tag, old: Oracle, c: &mut Counts) {
    let [a, b] = pair;
    c.successors += 1;
    // Independent torn-write ordering points, then both completed
    // acceptances, then volatile matching applications before selection.
    for step in 0..10 {
        let mut state = base;
        let mut proof = Proof::default();
        match step {
            0 => {}
            1 => state.stage(a, tag, 1, false),
            2 => state.stage(a, tag, 3, false),
            3 => state.stage(a, tag, 0, true),
            4 => state.stage(a, tag, 1, true),
            _ => {
                state.stage(a, tag, 3, true);
                proof.voted[a] = Some(tag);
                if step == 6 {
                    state.stage(b, tag, 1, false);
                }
                if step >= 7 {
                    state.stage(b, tag, 3, true);
                    proof.voted[b] = Some(tag);
                }
                if step >= 8 {
                    proof.applied[a] = Some(tag);
                }
                if step == 9 {
                    proof.applied[b] = Some(tag);
                }
            }
        }
        c.interruptions += 1;
        c.prior_reads += state.assert_reads(old);
        // Pending acceptances are adoption candidates, never a fresh
        // frontier. In particular a lost second vote is not a negative.
        for survivors in PAIRS {
            let visible = survivors
                .into_iter()
                .filter(|&id| proof.voted[id] == Some(tag))
                .count();
            match visible {
                0 => c.no_vote_visible += 1,
                1 => c.one_vote_visible += 1,
                _ => c.both_votes_visible += 1,
            }
        }
        let next = state.selected(pair, tag, proof);
        if step == 8 {
            c.one_application += 1;
        }
        if step < 9 {
            assert!(next.is_none());
        } else {
            c.matching_applications += 1;
            let mut expected = old;
            advance(&mut expected, tag);
            c.successor_reads += next.unwrap().assert_reads(expected);
            proof.applied[b] = Some(Tag::new(3, 3));
            assert!(state.selected(pair, tag, proof).is_none());
        }
    }
}

#[test]
fn exhaustive_bounded_anchor_rank_cuts() {
    let mut c = Counts::default();
    for mut schedule in 0..18usize.pow(3) {
        let mut state = Installation::default();
        let mut oracle = [None, None];
        c.schedules += 1;
        for height in 1..=3 {
            let choice = schedule % 18;
            schedule /= 18;
            let [a, b] = PAIRS[choice % 3];
            let tag = Tag::new(height, (choice / 3 % 3 + 1) as u8);
            if choice >= 9 {
                let rival = Tag {
                    attempt: tag.attempt - 1,
                    buckets: if tag.buckets == 1 { 2 } else { 1 },
                    ..tag
                };
                state.stage(3 - a - b, rival, 3, true);
                c.rivals += 1;
            }
            select(&mut state, [a, b], tag);
            advance(&mut oracle, tag);
            c.selected_group_reads += state.assert_reads(oracle);
        }
        for [a, b] in PAIRS {
            for keys in 1..=3 {
                for order in [[a, b], [b, a]] {
                    interrupt(state, order, Tag::new(4, keys), oracle, &mut c);
                }
            }
        }
    }
    assert_eq!(c.schedules, 5832);
    assert_eq!(c.successors, c.schedules * 18);
    assert_eq!(c.interruptions, c.successors * 10);
    assert_eq!(c.one_vote_visible, c.successors * (2 * 2 + 3 * 2));
    assert_eq!(c.both_votes_visible, c.successors * 3);
    assert_eq!(
        c.no_vote_visible + c.one_vote_visible + c.both_votes_visible,
        c.interruptions * 3
    );
    assert_eq!(c.one_application, c.matching_applications);
    assert_eq!(c.prior_reads, 6 * c.interruptions);
    assert_eq!(c.successor_reads, 6 * c.successors);
    println!(
        "\nQOREDB_ANCHOR_CUTS {}",
        json!({
            "schema":"qoredb-goals/anchor-rank-cuts/v1","protocol_sha256":sha256_hex(PLAN),
            "synthetic":true,"qualification_evidence":false,"promotion":false,
            "deployment_authorized":false,"hardware_timing":false,"election_claimed":false,
            "reserved_positions_per_successor":WIDTH,"counts":c
        })
    );
}

#[test]
fn stale_and_missing_addresses_are_not_choices() {
    let mut state = Installation::default();
    let old = Tag::new(1, 1);
    select(&mut state, [0, 1], old);
    let rival = Tag {
        height: 2,
        attempt: 3,
        buckets: 1,
    };
    state.stage(2, rival, 3, true);
    select(&mut state, [0, 1], Tag::new(2, 2));
    // Height alone would select this skipped site's wrong page.
    assert_eq!(state.sites[2].current(1, 0).unwrap(), Some((0, rival)));
    assert_eq!(state.read([0, 2], 0), Ok(Some(old)));
    select(&mut state, [1, 2], Tag::new(3, 2));
    // Rank alone would now expose the orphan. Its descriptor says otherwise.
    assert_eq!(state.sites[2].cells[0][0], Cell::Page(state.high[2], rival));
    assert_eq!(state.read([0, 2], 0), Ok(Some(old)));
    let mut missing = state;
    missing.sites[0].descriptor[1] = None;
    assert_eq!(missing.read([0, 2], 0), Err("missing descriptor"));
    missing.sites[0].cells[0][0] = Cell::Damaged;
    assert_eq!(missing.read([0, 2], 0), Err("damaged address"));
    // Destroying the only surviving prior cell, either by premature
    // overwrite or by silent rollback, creates the same false absence.
    for lost in [Cell::Page(3, Tag::new(4, 1)), Cell::Empty] {
        let mut broken = state;
        broken.sites[0].cells[0][0] = lost;
        assert_eq!(broken.read([0, 2], 0), Ok(None));
    }
    let mut split = state;
    let bad = Tag { attempt: 19, ..old };
    split.sites[1].cells[0][0] = Cell::Page(1, bad);
    split.sites[1].descriptor[1] = Some(bad);
    assert_eq!(split.read([0, 1], 0), Err("split replies"));
}
