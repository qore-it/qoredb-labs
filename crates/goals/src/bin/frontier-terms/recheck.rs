//! Recheck eligible documents rather than trusting an unavailable representative.
use crate::{
    corpus::{self, Hit, ViewCorpus, guarded_sequential},
    index::{IndexSet, POSTING_BYTES, REP_PAGE_BYTES, fingerprint},
    model::{History, VersionId},
    query::{LAST, intersect},
};
use qoredb_goals::canonical::sha256_hex;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

type Coverage = BTreeMap<u8, BTreeSet<VersionId>>;

fn represented(set: &IndexSet) -> Coverage {
    set.borrow
        .buckets
        .iter()
        .map(|(&key, bucket)| {
            let ids = bucket
                .iter()
                .flat_map(|item| item.postings.iter().map(|p| p.id))
                .collect();
            (key, ids)
        })
        .collect()
}

fn commitment(map: &Coverage, domain: [u8; 16], branch: u16) -> String {
    let rows: Vec<_> = map
        .iter()
        .map(|(fp, ids)| (*fp, ids.iter().map(VersionId::key).collect::<Vec<_>>()))
        .collect();
    sha256_hex(&serde_json::to_vec(&(domain, branch, LAST, rows)).expect("integer-keyed coverage"))
}

pub struct Verified<'a> {
    source: &'a IndexSet,
    branch: u16,
    map: Coverage,
    root: String,
}

impl<'a> Verified<'a> {
    pub fn certify(history: &History, branch: u16, set: &'a IndexSet) -> Result<Self, String> {
        let mut expected = Coverage::new();
        for version in history
            .branch_versions(branch, LAST)
            .map_err(|e| e.to_string())?
        {
            if let Some(text) = version.text() {
                for token in text.split_ascii_whitespace() {
                    expected
                        .entry(fingerprint(&token.to_ascii_lowercase()))
                        .or_default()
                        .insert(version.id);
                }
            }
        }
        let map = represented(set);
        if expected != map || map.is_empty() {
            return Err("incomplete candidate coverage".into());
        }
        let root = commitment(&expected, history.domain, branch);
        Ok(Self {
            source: set,
            branch,
            map,
            root,
        })
    }

    pub fn challenge(&self, history: &History, corpus: &ViewCorpus) -> Result<Value, String> {
        let doc = corpus.docs.first().ok_or("empty challenge")?;
        let term = doc
            .text
            .split_ascii_whitespace()
            .next()
            .ok_or("missing challenge word")?
            .to_ascii_lowercase();
        let bucket = fingerprint(&term);
        let mut changed = self.map.clone();
        let withdrawn = changed.get_mut(&bucket).is_some_and(|s| s.remove(&doc.id));
        let signed = commitment(&changed, history.domain, self.branch);
        let same = commitment(&changed, history.domain, self.branch) == signed;
        let binding = if signed == self.root {
            Some(self)
        } else {
            None
        };
        let mut cost = Cost::default();
        let result = lookup(binding, corpus, std::slice::from_ref(&term), &mut cost);
        if !withdrawn
            || !same
            || binding.is_some()
            || cost.untrusted_scans != 1
            || !result.iter().any(|r| r.id == doc.id)
            || result != corpus::rank(corpus, &[term])
        {
            return Err("incomplete bucket passed activation or lost an answer".into());
        }
        Ok(
            json!({"branch":self.branch,"root":self.root,"rehashed":signed,"removed":doc.id.key(),
            "bucket":bucket,"refused":true,"recovered_hits":result.len(),"scan_bytes":cost.untrusted_bytes}),
        )
    }
}

#[derive(Default, Serialize)]
pub struct Cost {
    pub lookups: u64,
    pub verification_pages: u64,
    pub fallbacks: u64,
    pub empty_unions: u64,
    pub candidates: u64,
    pub confirmed_nonempty: u64,
    pub postings: u64,
    pub scan_bytes: u64,
    pub candidate_bytes: u64,
    pub choice_bytes: u64,
    pub candidate_choices: u64,
    pub untrusted_scans: u64,
    pub untrusted_bytes: u64,
}

pub fn lookup(
    coverage: Option<&Verified<'_>>,
    view: &ViewCorpus,
    terms: &[String],
    cost: &mut Cost,
) -> Vec<Hit> {
    let visible = view.visible_ids();
    let active = coverage.filter(|c| c.branch == view.branch && view.cut_position <= LAST);
    let mut parts = vec![];
    for word in terms {
        cost.lookups += 1;
        let scan = guarded_sequential(view.body_bytes());
        let Some(c) = active else {
            cost.untrusted_scans += 1;
            cost.untrusted_bytes += scan;
            parts.push(corpus::scan_term(view, word));
            continue;
        };
        let verified = c.source.borrow_lookup(word, &view.grant, &visible);
        cost.verification_pages += verified.meter.pages;
        if verified.verified {
            parts.push(
                verified
                    .postings
                    .iter()
                    .map(|v| (v.id, u64::from(v.freq)))
                    .collect(),
            );
            continue;
        }
        cost.fallbacks += 1;
        let (_, entries) = c.source.bucket(word);
        let postings = entries.iter().map(|e| e.postings.len() as u64).sum::<u64>();
        let versions: BTreeSet<_> = c
            .map
            .get(&fingerprint(word))
            .into_iter()
            .flat_map(|ids| ids.intersection(&visible))
            .collect();
        let mut matches = BTreeMap::new();
        for doc in view.docs.iter().filter(|d| versions.contains(&d.id)) {
            let count = doc
                .text
                .split_ascii_whitespace()
                .filter(|t| t.eq_ignore_ascii_case(word))
                .count();
            if count > 0 {
                matches.insert(doc.id, count as u64);
            }
        }
        let fetch = versions.len() as u64 * REP_PAGE_BYTES;
        let list = postings * POSTING_BYTES;
        cost.candidates += versions.len() as u64;
        cost.postings += postings;
        cost.empty_unions += u64::from(versions.is_empty());
        cost.confirmed_nonempty += u64::from(!matches.is_empty());
        cost.scan_bytes += scan;
        cost.candidate_bytes += list + fetch;
        cost.choice_bytes += list + fetch.min(scan);
        cost.candidate_choices += u64::from(fetch < scan);
        if fetch >= scan {
            let full = corpus::scan_term(view, word);
            assert_eq!(matches, full);
        }
        parts.push(matches);
    }
    corpus::rank_frequencies(view, &intersect(parts))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        corpus::Doc,
        model::{Edit, Version},
    };

    #[test]
    fn a_document_with_colliding_terms_is_only_scored_once() {
        let a = "west";
        let b = "key";
        assert_eq!(fingerprint(a), fingerprint(b));
        let vs: Vec<_> = ["west key", "west west key"]
            .into_iter()
            .enumerate()
            .map(|(i, s)| Version {
                id: VersionId {
                    branch: 0,
                    position: i as u64 + 1,
                    ordinal: 0,
                },
                key: 1,
                time: i as i64,
                edit: Edit::Put(s.into()),
                policy: 0,
                actor: 0,
                domain: [7; 16],
            })
            .collect();
        let doc = Doc {
            id: vs[1].id,
            key: 1,
            time: 1,
            text: "west west key".into(),
            tokens: 3,
        };
        let set = crate::index::build_versions(vs);
        let view = ViewCorpus {
            name: "collision",
            branch: 0,
            cut_position: 2,
            selection: corpus::Selection::Latest,
            policy: 0,
            docs: vec![doc],
            n: 1,
            total_tokens: 3,
            visible_versions: 2,
            deleted: vec![],
            ineligible: vec![],
            cross_branch_versions: 0,
            uninherited_parent_versions: 0,
            foreign_domain_versions: 0,
            tie_resolved: 0,
            tie_example: None,
            grant: crate::grant::Grant {
                policy: 0,
                denied: BTreeSet::new(),
                blocked: BTreeSet::new(),
                erased: BTreeSet::new(),
            },
        };
        let active = Verified {
            source: &set,
            branch: 0,
            map: represented(&set),
            root: "test".into(),
        };
        let mut cost = Cost::default();
        let hits = lookup(Some(&active), &view, &[a.into()], &mut cost);
        assert_eq!(cost.candidates, 1);
        assert_eq!(hits[0].freq, 2);
        let mut foreign = view.clone();
        foreign.branch = 2;
        assert_eq!(
            lookup(Some(&active), &foreign, &[a.into()], &mut cost),
            hits
        );
        assert_eq!(cost.untrusted_scans, 1);
    }
}
