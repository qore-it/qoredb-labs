use super::*;
use qoredb_goals::temporal::{
    Choice,
    reader::{Meter, Query, State},
};
use sha2::{Digest, Sha256};

#[derive(Default)]
struct Totals {
    total: usize,
    live: usize,
    deleted: usize,
    empty: usize,
    no_data: usize,
    hit: usize,
    bound: Sha256,
}

impl Totals {
    fn check(
        &mut self,
        reader: &mut Reader,
        fence: Fence,
        q: Query,
        facts: &[Fact],
        bytes: &[Vec<u8>],
    ) -> Result<()> {
        let expected = temporal::reference(facts, q.key, q.branch, q.cut, q.choice);
        let before = reader.meter.data;
        let actual = reader.point(q, fence, fence)?;
        if actual.selected != expected || actual.query != q || actual.anchor != fence.anchor {
            return Err("wrong version or context".into());
        }
        let reads = reader.meter.data - before;
        if reads > 1 {
            return Err("hidden data fetch on state-at".into());
        }
        if reads == 0 {
            self.no_data += 1;
        }
        match expected {
            Some(v) if !v.deleted => {
                let index = v.band as usize * 9 + v.slot();
                if actual.state != State::Live
                    || actual.payload.as_ref() != Some(&bytes[index])
                    || reads != 1
                {
                    return Err("wrong live page or data charge".into());
                }
                if actual.hit() {
                    self.hit += 1;
                }
                self.bound.update(v.wire());
                self.live += 1;
            }
            Some(v) => {
                if actual.state != State::Deleted || actual.payload.is_some() || actual.hit() {
                    return Err("deleted version was revived".into());
                }
                self.bound.update(v.wire());
                self.deleted += 1;
            }
            None => {
                if actual.state != State::NeverExisted || actual.payload.is_some() {
                    return Err("unexpected temporal negative".into());
                }
                self.empty += 1;
                self.bound.update([0; 32]);
            }
        }
        self.total += 1;
        Ok(())
    }
}

pub(super) fn points(dir: &Path, layout: &str, facts: &[Fact], fence: Fence) -> Result<Value> {
    let shape = dir
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.split_once('-'))
        .ok_or("missing case")?
        .0;
    let mut cold = Reader::new(dir, layout, fence.anchor, false)?;
    let mut hot = Reader::new(dir, layout, fence.anchor, true)?;
    let mut effective = Totals::default();
    let mut recorded = Totals::default();
    let mut resident = Totals::default();
    let mut rec_reads = 0u64;
    let mut rec_index = 0u64;
    let mut disagreements = 0;
    for key in 0..KEYS {
        let mut bytes = vec![];
        for band in 0..4 {
            let family = temporal::source(shape, key, band)?;
            for v in 0..9 {
                bytes.push(family.page(v, 1).to_vec());
            }
        }
        let versions: Vec<_> = facts.iter().skip(key).step_by(KEYS).copied().collect();
        for branch in 0..3 {
            for cut in 0..=18 {
                let q = |choice| Query {
                    key: versions[0].key,
                    branch,
                    cut,
                    choice,
                    page: 1,
                };
                for t in -1..=64 {
                    let query = q(Choice::Effective(t));
                    effective.check(&mut cold, fence, query, &versions, &bytes)?;
                    resident.check(&mut hot, fence, query, &versions, &bytes)?;
                    if (0..=18).contains(&t)
                        && temporal::reference(&versions, query.key, branch, cut, query.choice)
                            != temporal::reference(
                                &versions,
                                query.key,
                                branch,
                                cut,
                                Choice::Recorded(t as u16),
                            )
                    {
                        disagreements += 1;
                    }
                }
                let old = cold.meter;
                for t in 0..=18 {
                    recorded.check(&mut cold, fence, q(Choice::Recorded(t)), &versions, &bytes)?;
                }
                for c in [Choice::Oldest, Choice::Latest] {
                    recorded.check(&mut cold, fence, q(c), &versions, &bytes)?;
                }
                rec_reads += cold.meter.data - old.data;
                rec_index += cold.meter.auxiliary - old.auxiliary;
            }
        }
    }
    let hash = sha256_hex(&effective.bound.finalize());
    let logical = sha256_hex(&[hash.as_bytes(), &recorded.bound.finalize()[..]].concat());
    if hash != sha256_hex(&resident.bound.finalize())
        || hot.meter.auxiliary != 0
        || cold.meter.data - rec_reads != hot.meter.data
        || hot.meter.data + effective.no_data as u64 != effective.total as u64
    {
        return Err("residency changed selection or traffic".into());
    }
    let cold_effective = Meter {
        data: cold.meter.data - rec_reads,
        auxiliary: cold.meter.auxiliary - rec_index,
        ..Meter::default()
    };
    Ok(
        json!({"logical":logical,"effective":effective.total,"recorded":recorded.total,"live":effective.live,
        "empty":effective.empty,"deleted":effective.deleted,"hits":effective.hit,"different_axes":disagreements,
        "cold":cold_effective,"hot":hot.meter,"index_only":effective.no_data,
        "recorded_data":rec_reads,"recorded_auxiliary":rec_index}),
    )
}
