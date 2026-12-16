//! Stage at most one already-sealed extent. The catalog switches the whole group or none.
use super::*;
use crate::{
    require_health,
    tier::{EXTENT_BYTES, ExtentStage},
};

pub(crate) struct ExtentTransfer {
    tier: Tier,
    prior: Routes,
    proposed: Routes,
    keys: Vec<u64>,
    bodies: Vec<Vec<u8>>,
    proofs: Vec<Vec<u8>>,
    stage: ExtentStage,
    pub work: Vec<WindowWork>,
    pub bytes: u64,
    pub rows: u64,
}

impl ExtentTransfer {
    pub fn created(&self) -> bool {
        self.stage.created
    }

    pub fn prepare(reader: &Store, mut preview: Preview) -> Result<Self> {
        let tier = reader
            .tier
            .as_ref()
            .filter(|t| t.coded())
            .ok_or(Error::Invalid("coded tier required"))?;
        let width = tier.extent_width();
        if !(2..=256).contains(&width) {
            return Err(Error::Invalid("invalid coded extent width"));
        }
        reader.observe(|| {
            let tx = reader.db.begin_read().storage()?;
            let prior = marker(&tx.open_table(METADATA).storage()?)?
                .ok_or(Error::Corrupt("missing sealed extent prefix"))?;
            let info = schema::read_info(&tx)?;
            let initial = prior
                .external
                .unwrap_or_else(|| Prefix::empty(info.store_id));
            if initial.id != info.store_id
                || prior.sealed.id != info.store_id
                || prior.sealed.through > info.head
                || prior.indexed != prior.external
                || prior.extent.map(|c| c.width) != prior.external.map(|_| width)
                || initial.through >= prior.sealed.through
            {
                return Err(Error::Corrupt("extent publication prefix changed"));
            }
            let packs = tx.open_table(PACKS).storage()?;
            let mut proposed = prior;
            let mut keys = Vec::new();
            let mut bodies = Vec::new();
            let mut locs = Vec::new();
            let mut work = Vec::new();
            let mut bytes = 0;
            let mut previous = initial;
            for row in packs
                .range(initial.through + 1..=prior.sealed.through)
                .storage()?
                .take(width)
            {
                let (key, raw) = row.storage()?;
                let raw = raw.value();
                if !bodies.is_empty() && raw.len() > EXTENT_BYTES.saturating_sub(bytes) {
                    break;
                }
                let dir = prior.directory(key.value(), raw)?;
                external::check_range(&tx, raw, &dir, previous, &prior)?;
                let decision = proposed.decide(tier, &packs, dir.prefix, raw.len(), preview)?;
                let mut loc = Locator::new(raw);
                loc.route = decision.selection;
                proposed.advance(tier, loc, dir.prefix, &decision)?;
                proposed.indexed = Some(dir.prefix);
                preview = decision.work.next;
                work.push(decision.work);
                previous = dir.prefix;
                keys.push(key.value());
                locs.push(loc);
                bytes += raw.len();
                bodies.push(raw.to_vec());
            }
            drop(packs);
            drop(tx);
            extent_layout(initial.through, &mut locs)?;
            let mut census = prior.extent.unwrap_or(Census {
                width,
                ..Default::default()
            });
            let mut proofs = Vec::with_capacity(locs.len());
            for ((&key, loc), body) in keys.iter().zip(&locs).zip(&bodies) {
                let dir = prior.directory(key, body)?;
                proofs.push(proof::build(*loc, body, &dir)?);
                census.add(*loc)?;
            }
            census.check(previous)?;
            proposed.extent = Some(census);
            tier.check_binding()?;
            let stage = tier.pool().expect("coded").stage_extent(&locs, &bodies)?;
            #[cfg(test)]
            external::crash(1);
            Ok(Self {
                tier: tier.clone(),
                prior,
                proposed,
                keys,
                bodies,
                proofs,
                stage,
                work,
                bytes: bytes as u64,
                rows: previous.through - initial.through,
            })
        })
    }

    pub fn install(self, writer: &mut Store) -> Result<()> {
        if !writer.tier.as_ref().is_some_and(|t| t.same(&self.tier)) {
            return Err(Error::Invalid(
                "tier binding changed during extent transfer",
            ));
        }
        writer.observe(|| {
            self.tier.check_binding()?;
            self.tier
                .pool()
                .expect("coded")
                .confirm_extent(&self.stage)?;
            let tx = writer.begin_write()?;
            {
                let mut meta = tx.open_table(METADATA).storage()?;
                let mut current = marker(&meta)?.ok_or(Error::Corrupt("lost extent source"))?;
                if current.external != self.prior.external {
                    return Err(Error::Invalid("stale extent preparation"));
                }
                let mut packs = tx.open_table(PACKS).storage()?;
                if current.sealed.id != self.prior.sealed.id
                    || current.sealed.through < self.prior.sealed.through
                    || current.extent != self.prior.extent
                    || current.indexed != self.prior.indexed
                    || current.placement != self.prior.placement
                    || packs.len().storage()? != current.sealed.partitions
                {
                    return Err(Error::Corrupt("extent source coverage changed"));
                }
                for ((key, body), proof) in self.keys.iter().zip(&self.bodies).zip(&self.proofs) {
                    let previous = packs.insert(*key, proof.as_slice()).storage()?;
                    if !previous.is_some_and(|p| p.value() == body.as_slice()) {
                        return Err(Error::Corrupt("extent source changed"));
                    }
                }
                current.external = self.proposed.external;
                current.indexed = self.proposed.indexed;
                current.extent = self.proposed.extent;
                current.placement = self.proposed.placement;
                meta.insert(LAYOUT_KEY, current.encode().as_slice())
                    .storage()?;
            }
            require_health(&writer.poisoned)?;
            #[cfg(test)]
            external::crash(2);
            tx.commit()
                .map_err(|e| Error::OutcomeUnknown(e.to_string()))?;
            #[cfg(test)]
            external::crash(3);
            Ok(())
        })
    }
}
