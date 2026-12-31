//! One order entry per pack. Retry, feed and entity keys reference logical
//! positions, not this address; moving a pack changes only the order tree.
use super::{
    Blob, Decision, Encoding, Engine, Error, Lane, MAX_GROUP, MAX_PACK, PackInfo, Placement,
    Result, add,
    catalog::{Changes, Index, Session},
    disk::digest,
    tree,
};
use qoredb::TransactionStatus;
use serde::{Deserialize, Serialize};

const MAGIC: &[u8] = b"KEYFRM02";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(test, derive(PartialEq, Eq))]
#[serde(deny_unknown_fields)]
pub(super) struct Address {
    pub info: PackInfo,
    pub primary: Blob,
    pub replica: Blob,
    pub(super) logical: String,
}

fn lane(placement: Placement) -> Lane {
    match placement {
        Placement::Hot => Lane::Hot,
        Placement::Online => Lane::Online,
    }
}

fn encode(records: &[Decision], encoding: Encoding) -> Result<Vec<u8>> {
    let raw = match encoding {
        Encoding::Json => serde_json::to_vec(records)?,
        Encoding::Framed => {
            let mut raw = MAGIC.to_vec();
            for record in records {
                let data = serde_json::to_vec(record)?;
                let n = u32::try_from(data.len()).map_err(|_| Error::Limit("decision bytes"))?;
                raw.extend(n.to_le_bytes());
                raw.extend(data);
            }
            raw
        }
    };
    if raw.len() > MAX_PACK {
        return Err(Error::Limit("pack exceeds 16 MiB"));
    }
    Ok(raw)
}

fn decode(raw: &[u8], encoding: Encoding) -> Result<Vec<Decision>> {
    match encoding {
        Encoding::Json => Ok(serde_json::from_slice(raw)?),
        Encoding::Framed => {
            let mut rest = raw
                .strip_prefix(MAGIC)
                .ok_or(Error::Corrupt("pack format"))?;
            let mut rows = Vec::new();
            while !rest.is_empty() {
                if rows.len() == MAX_GROUP || rest.len() < 4 {
                    return Err(Error::Corrupt("bad frame boundary"));
                }
                let size = u32::from_le_bytes(rest[..4].try_into().unwrap()) as usize;
                let (data, next) = rest[4..]
                    .split_at_checked(size)
                    .ok_or(Error::Corrupt("truncated frame"))?;
                rows.push(serde_json::from_slice(data)?);
                rest = next;
            }
            Ok(rows)
        }
    }
}

fn ordinal(data: &[u8]) -> Result<u64> {
    data.try_into()
        .map(u64::from_be_bytes)
        .map_err(|_| Error::Corrupt("position key"))
}

impl Session<'_> {
    pub fn address(&mut self, position: u64) -> Result<Address> {
        if position == 0 || position > self.head.positions {
            return Err(Error::Invalid("position outside history"));
        }
        let root = self.head.order.clone();
        #[cfg(test)]
        let start = self.disk.capture.as_ref().map_or(0, |c| c.reads.len());
        let (key, data) = tree::floor(self, &root, &position.to_be_bytes())?
            .ok_or(Error::Corrupt("order gap"))?;
        #[cfg(test)]
        if let Some(c) = &mut self.disk.capture {
            c.eyelet.positions.push(position);
            c.eyelet.order_reads.extend(start..c.reads.len());
        }
        #[cfg(test)]
        if self.head.eyelet.is_some() {
            let first = ordinal(&key)?;
            return self.checked_address(first, position, super::eyelet::order(first, &data)?);
        }
        let entry = serde_json::from_slice(&data)?;
        self.checked_address(ordinal(&key)?, position, entry)
    }

    pub fn checked_address(&self, first: u64, position: u64, entry: Address) -> Result<Address> {
        let count = u64::from(entry.info.decisions);
        let a = &entry.primary;
        let b = &entry.replica;
        a.validate()?;
        b.validate()?;
        if first == 0
            || first != entry.info.first
            || !(1..=MAX_GROUP as u64).contains(&count)
            || position < first
            || position - first >= count
            || first
                .checked_add(count - 1)
                .is_none_or(|end| end > self.head.positions)
            || a.lane != lane(entry.info.placement)
            || b.lane != Lane::Replica
            || a.digest != b.digest
            || a.bytes != entry.info.bytes_per_copy
            || b.bytes != a.bytes
            || a.revision != b.revision
            || a.revision > self.head.revision
        {
            return Err(Error::Corrupt("invalid pack address"));
        }
        Ok(entry)
    }

    fn inspect_rows(&self, entry: &Address, raw: &[u8]) -> Result<Vec<Decision>> {
        let rows = decode(raw, entry.info.encoding)?;
        if rows.len() != usize::from(entry.info.decisions)
            || digest(&serde_json::to_vec(&rows)?) != entry.logical
        {
            return Err(Error::Corrupt("altered decision pack"));
        }
        for (i, row) in rows.iter().enumerate() {
            let v = &row.outcome;
            let committed = v.status == TransactionStatus::Committed;
            if row.position != add(entry.info.first, i as u64)?
                || v.store_id != self.head.domain
                || v.base.is_none_or(|base| base > v.checked_through)
                || v.sequence.is_some() != committed
                || v.sequence
                    .is_some_and(|seq| v.checked_through.checked_add(1) != Some(seq))
                || (v.status == TransactionStatus::Conflict) != v.conflict.is_some()
                || row.events.len() != usize::from(v.events)
                || row.events.is_empty() == committed
                || row.events.iter().enumerate().any(|(k, e)| {
                    usize::from(e.id.ordinal) != k || Some(e.id.transaction) != v.sequence
                })
            {
                return Err(Error::Corrupt("decision identity or shape"));
            }
        }
        Ok(rows)
    }

    pub fn load(&mut self, entry: &Address) -> Result<Vec<Decision>> {
        let raw = match self.disk.read(&entry.primary) {
            Ok(bytes) => bytes,
            Err(_) => {
                self.disk.work.fallback_reads += 1;
                self.disk
                    .read(&entry.replica)
                    .map_err(|_| Error::Corrupt("neither copy validates"))?
            }
        };
        self.inspect_rows(entry, &raw)
    }

    pub fn decision(&mut self, position: u64) -> Result<Decision> {
        #[cfg(test)]
        let start = self.disk.capture.as_ref().map_or(0, |c| c.reads.len());
        let entry = self.address(position)?;
        #[cfg(test)]
        {
            if let Some(c) = &mut self.disk.capture {
                c.skein.lookups.push((position, start..c.reads.len()));
            }
            if self.disk.skein != super::skein::Policy::Off {
                return self.shared_decision(&entry, position);
            }
        }
        let mut pack = self.load(&entry)?;
        Ok(pack.swap_remove((position - entry.info.first) as usize))
    }

    pub fn stage_pack(
        &mut self,
        rows: &[Decision],
        place: Placement,
        encoding: Encoding,
    ) -> Result<Address> {
        if rows.is_empty() || rows.len() > MAX_GROUP {
            return Err(Error::Limit("pack count"));
        }
        let data = encode(rows, encoding)?;
        let info = PackInfo {
            first: rows[0].position,
            decisions: rows.len() as u8,
            placement: place,
            encoding,
            bytes_per_copy: data.len() as u64,
        };
        let address = Address {
            info,
            logical: digest(&serde_json::to_vec(rows)?),
            primary: self.stage(lane(place), data.clone())?,
            replica: self.stage(Lane::Replica, data.clone())?,
        };
        if self.inspect_rows(&address, &data)? != rows {
            return Err(Error::Corrupt("pack round trip"));
        }
        Ok(address)
    }

    pub fn write_pack(
        &mut self,
        rows: &[Decision],
        place: Placement,
        encoding: Encoding,
    ) -> Result<Address> {
        let address = self.stage_pack(rows, place, encoding)?;
        #[cfg(test)]
        let data = if self.head.eyelet.is_some() {
            super::eyelet::encode(&address)?
        } else {
            serde_json::to_vec(&address)?
        };
        #[cfg(not(test))]
        let data = serde_json::to_vec(&address)?;
        let edits = Changes::from([(address.info.first.to_be_bytes().to_vec(), data)]);
        self.apply(Index::Order, &edits)?;
        Ok(address)
    }
}

impl Engine {
    pub fn pack(&mut self, position: u64) -> Result<PackInfo> {
        self.run(|s| Ok(s.address(position)?.info))
    }

    /// Re-encode or repair the whole packet containing `position`. Old
    /// physical copies retire after the new selection has been synced.
    pub fn relocate(
        &mut self,
        position: u64,
        placement: Placement,
        encoding: Encoding,
    ) -> Result<PackInfo> {
        self.run(|s| {
            let old = s.address(position)?;
            let rows = s.load(&old)?;
            let new = s.write_pack(&rows, placement, encoding)?;
            if new.logical != old.logical {
                return Err(Error::Corrupt("relocation changed contents"));
            }
            #[cfg(test)]
            if let Some(route) = &mut s.head.eyelet {
                route.divert(old.info.first);
            }
            s.retire(old.primary)?;
            s.retire(old.replica)?;
            Ok(new.info)
        })
    }

    /// Check *both* selected copies and each request and committed-event
    /// address, not just the first readable replica. No repair is implicit.
    pub fn verify_pack(&mut self, position: u64) -> Result<PackInfo> {
        self.run(|s| {
            let address = s.address(position)?;
            let a = s.disk.read(&address.primary)?;
            let b = s.disk.read(&address.replica)?;
            if a != b {
                return Err(Error::Corrupt("replicas disagree"));
            }
            for d in s.inspect_rows(&address, &a)? {
                if s.position(&d.branch, &d.outcome.request_id)? != Some(d.position) {
                    return Err(Error::Corrupt("request coverage"));
                }
                if let Some(seq) = d.outcome.sequence {
                    let pos =
                        s.fetch::<u64>(Index::State, &super::catalog::feed(&d.branch, seq))?;
                    if pos != Some(d.position) {
                        return Err(Error::Corrupt("feed coverage"));
                    }
                    for e in d.events {
                        let key = super::catalog::event(&d.branch, &e.entity, seq);
                        #[cfg(test)]
                        if s.head.eyelet.is_some() {
                            s.audit_eyelet(&key, &address, d.position, e.id.ordinal)?;
                            continue;
                        }
                        let at = s
                            .fetch::<super::catalog::EventRef>(Index::State, &key)?
                            .ok_or(Error::Corrupt("event coverage"))?;
                        if at.position != d.position || at.ordinal != e.id.ordinal {
                            return Err(Error::Corrupt("event coverage"));
                        }
                        #[cfg(test)]
                        super::clasp::check(at, &e)?;
                    }
                }
            }
            Ok(address.info)
        })
    }
}
