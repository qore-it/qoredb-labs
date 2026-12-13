use std::collections::BTreeMap;

use super::super::*;
use super::{Lookup, nearer, select, tokens};

impl Reader {
    fn commitment(&self, through: u8) -> Result<String> {
        if through == 0 {
            return Ok(super::genesis(&self.domain));
        }
        Ok(self.row(through)?.commitment.clone())
    }

    /// A pin carries the current policy and the immutable commitment at the cut.
    pub fn pin(&self, through: u8) -> Result<Pin> {
        Ok(Pin {
            domain: self.domain.clone(),
            through,
            commitment: self.commitment(through)?,
            policy: self.policy,
        })
    }

    fn bind(&self, pin: &Pin) -> Result<()> {
        if pin.domain != self.domain {
            return Err(Failure::Invalid);
        }
        if pin.through > self.through || pin.policy != self.policy {
            return Err(Failure::Stale);
        }
        if pin.commitment != self.commitment(pin.through)? {
            return Err(Failure::Stale);
        }
        Ok(())
    }

    /// Only an exactly matching, published intent returns its recorded outcome.
    pub fn retry(&self, intent: &Intent) -> Result<Option<Receipt>> {
        if intent.domain != self.domain {
            return Err(Failure::Mismatch);
        }
        let Some(slot) = self
            .indexes
            .iter()
            .find_map(|index| index.ids.get(&intent.id).copied())
        else {
            return Ok(None);
        };
        if slot == 0 {
            return Err(Failure::Corrupt);
        }
        if slot > self.through {
            return Ok(None);
        }
        let row = self.row(slot)?;
        if row.receipt.id != intent.id {
            return Err(Failure::Corrupt);
        }
        if tag(intent)? != row.body.digest {
            return Err(Failure::Mismatch);
        }
        Ok(Some(row.receipt))
    }

    fn latest(&self, key: u8, through: u8, effective: Option<i64>) -> Result<Option<Version>> {
        let mut best: Option<Version> = None;
        for index in &self.indexes {
            let Some(versions) = index.keys.get(&key) else {
                continue;
            };
            if let Some(found) = select(versions, self.through, through, effective)?
                && best.is_none_or(|old| nearer(&found, &old, effective))
            {
                best = Some(found);
            }
        }
        Ok(best)
    }

    pub fn point(
        &mut self,
        pin: &Pin,
        key: u8,
        effective: Option<i64>,
    ) -> Result<Option<Document>> {
        self.bind(pin)?;
        let Some(version) = self.latest(key, pin.through, effective)? else {
            return Ok(None);
        };
        Ok(Some(Lookup::new(self).document(key, version)?))
    }

    pub fn range(
        &mut self,
        pin: &Pin,
        start: u8,
        end: u8,
        effective: Option<i64>,
    ) -> Result<Vec<Document>> {
        self.bind(pin)?;
        if start >= end {
            return Ok(Vec::new());
        }
        let mut found: BTreeMap<u8, Version> = BTreeMap::new();
        for index in &self.indexes {
            for (key, versions) in index.keys.range(start..end) {
                if let Some(version) = select(versions, self.through, pin.through, effective)?
                    && found
                        .get(key)
                        .is_none_or(|old| nearer(&version, old, effective))
                {
                    found.insert(*key, version);
                }
            }
        }
        let erased = self.erased;
        let mut lookup = Lookup::new(self);
        let mut out = Vec::with_capacity(found.len());
        for (key, version) in found {
            if erased == Some(key) {
                continue;
            }
            out.push(lookup.document(key, version)?);
        }
        Ok(out)
    }

    /// Score is the exact count of whitespace-separated case-sensitive tokens.
    pub fn rank(
        &mut self,
        pin: &Pin,
        term: &str,
        effective: Option<i64>,
    ) -> Result<Vec<(u16, Document)>> {
        self.bind(pin)?;
        if term.is_empty() || term.split_whitespace().count() != 1 {
            return Ok(Vec::new());
        }
        let mut postings = Vec::new();
        for index in &self.indexes {
            if let Some(entries) = index.terms.get(term) {
                for &(slot, ordinal, key, tf) in entries {
                    if slot == 0 || slot > self.through || tf == 0 {
                        return Err(Failure::Corrupt);
                    }
                    if slot > pin.through || self.erased == Some(key) {
                        continue;
                    }
                    if let Some(version) = self.latest(key, pin.through, effective)?
                        && (version.slot, version.ordinal) == (slot, ordinal)
                    {
                        postings.push((key, version, tf));
                    }
                }
            }
        }
        let mut lookup = Lookup::new(self);
        let mut hits = Vec::new();
        for (key, version, score) in postings {
            let document = lookup.document(key, version)?;
            let text = document.text.as_deref().ok_or(Failure::Corrupt)?;
            if tokens(text, term) != score {
                return Err(Failure::Corrupt);
            }
            hits.push((score, document));
        }
        hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.key.cmp(&b.1.key)));
        Ok(hits)
    }

    /// A page of at most `limit` delivered transactions after `after`.
    pub fn feed(&mut self, pin: &Pin, after: u8, limit: u8) -> Result<Vec<Delivery>> {
        self.bind(pin)?;
        if !(1..=CAP).contains(&limit) {
            return Err(Failure::Limit);
        }
        if after > pin.through {
            return Err(Failure::Stale);
        }
        let mut lookup = Lookup::new(self);
        let mut out = Vec::new();
        let mut slot = after;
        while slot < pin.through && out.len() < usize::from(limit) {
            slot += 1;
            let row = lookup.reader.row(slot)?.clone();
            if row.receipt.verdict != Verdict::Commit || row.receipt.events == 0 {
                continue;
            }
            let intent = lookup.intent(slot)?.clone();
            if intent.puts.len() != usize::from(row.receipt.events) {
                return Err(Failure::Corrupt);
            }
            let mut changes = Vec::with_capacity(intent.puts.len());
            for (ordinal, put) in intent.puts.iter().enumerate() {
                let ordinal = u8::try_from(ordinal).map_err(|_| Failure::Corrupt)?;
                let text = if lookup.reader.erased == Some(put.key) {
                    None
                } else {
                    Some(put.value.clone())
                };
                changes.push(Document {
                    slot,
                    ordinal,
                    key: put.key,
                    time: put.time,
                    text,
                });
            }
            out.push(Delivery {
                slot,
                id: row.receipt.id,
                changes,
            });
        }
        Ok(out)
    }
}
