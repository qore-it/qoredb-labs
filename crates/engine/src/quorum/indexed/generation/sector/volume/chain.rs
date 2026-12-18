//! A read-only chain from genesis. No caller supplies the winning volume.
use super::*;

pub struct Chain {
    pub(super) volumes: Vec<Volume>,
    prefix: Option<prefix::Prefix>,
    stride: usize,
}

pub struct Routed {
    pub selection: Selection,
    pub prior_probed: bool,
    pub prior_won: bool,
}

impl PinSet<'_> {
    pub fn chain(&self, dir: &Path, missing: &[u8], adaptive: bool) -> Result<Chain> {
        self.open_chain(dir, missing, adaptive, true)
    }

    pub(super) fn open_chain(
        &self,
        dir: &Path,
        missing: &[u8],
        adaptive: bool,
        direct: bool,
    ) -> Result<Chain> {
        require(missing.len() <= LIMIT)?;
        let dir = std::path::absolute(dir).map_err(|_| Failure::Unavailable)?;
        let dirs = (0..missing.len())
            .map(|i| dir.join(i.to_string()))
            .collect::<Vec<_>>();
        self.open_at(missing, adaptive, direct, |i| Location::flat(&dirs[i]))
    }

    pub(super) fn open_at<'a>(
        &self,
        missing: &[u8],
        adaptive: bool,
        direct: bool,
        at: impl Fn(usize) -> Location<'a>,
    ) -> Result<Chain> {
        require(
            (1..=LIMIT).contains(&self.generations)
                && !missing.is_empty()
                && self.generations.is_multiple_of(missing.len()),
        )?;
        let size = self.generations / missing.len();
        let mut roots = vec![];
        for (i, &mask) in missing.iter().enumerate() {
            roots.extend(self.read_root(&at(i).role(mask.trailing_ones() as usize), mask, size)?);
        }
        require(hash(&roots) == self.root_sha256)?;
        let mut carry = Carry::new(adaptive, adaptive);
        let mut volumes = vec![];
        for (i, root) in roots.chunks(size * ROOT).enumerate() {
            carry.summaries.push(BTreeSet::new());
            volumes.push(self.restore(at(i), root, missing[i], direct, &mut carry)?);
        }
        require(carry.first == self.generations * SLOTS)?;
        let prefix = prefix::Prefix::build(&carry.summaries);
        let chain = Chain {
            volumes,
            prefix,
            stride: size * SLOTS,
        };
        chain.check()?;
        Ok(chain)
    }
}

impl Chain {
    pub fn directory(&self, volume: usize) -> Option<&[u8]> {
        self.volumes.get(volume).map(Volume::description)
    }

    pub fn summary(&self, volume: usize) -> Option<(i32, &[u8])> {
        self.volumes.get(volume)?;
        let tree = self.prefix.as_ref()?;
        Some((tree.min, tree.leaf(volume)))
    }

    pub fn alignment(&self) -> Option<Alignment> {
        let first = self.volumes[0].alignment()?;
        self.volumes
            .iter()
            .try_fold(first, |prior, v| prior.common_read(v.alignment()?))
    }

    fn check(&self) -> Result<()> {
        self.volumes.iter().try_for_each(Volume::check)
    }

    pub fn point(&self, key: u8, through: u64, sel: Select, access: Access) -> Result<Routed> {
        self.check()?;
        let answer = self.resolve(key, through, sel, access)?;
        self.check()?;
        Ok(answer)
    }

    // Caller holds the ownership fence or brackets this with a full stamp walk.
    pub(super) fn resolve(
        &self,
        key: u8,
        through: u64,
        sel: Select,
        access: Access,
    ) -> Result<Routed> {
        if through > (self.stride * self.volumes.len()) as u64
            || !matches!(sel, Select::Latest | Select::Effective(_))
        {
            return Err(Failure::Invalid);
        }
        let cut = through as usize;
        let current = cut.saturating_sub(1) / self.stride;
        let mut bill = Audit::default();
        let mut considered = 0;
        let mut search = |i: usize, select: Select| {
            self.volumes[i].locate(
                i * self.stride,
                (key, cut, select),
                access,
                &mut bill,
                &mut considered,
            )
        };
        let mut best = search(current, sel)?;
        let mut winner = current;
        let mut prior_probed = false;
        if current > 0
            && !best.is_some_and(|hit| sel == Select::Latest || sel == Select::Effective(hit.0))
        {
            if let Some(tree) = &self.prefix {
                if let Some((rank, index)) = tree.best(current, key, sel)
                    && best.is_none_or(|v| rank > v.0)
                {
                    prior_probed = true;
                    let exact = if sel == Select::Latest {
                        sel
                    } else {
                        Select::Effective(rank)
                    };
                    let hit = search(index, exact)?.ok_or(Failure::Corrupt)?;
                    require(hit.0 == rank)?;
                    best = Some(hit);
                    winner = index;
                }
            } else {
                for i in (0..current).rev() {
                    prior_probed = true;
                    if let Some(hit) = search(i, sel)?
                        && best.is_none_or(|v| hit > v)
                    {
                        best = Some(hit);
                        winner = i;
                        if sel == Select::Latest || sel == Select::Effective(hit.0) {
                            break;
                        }
                    }
                }
            }
        }
        let document = best
            .map(|hit| self.volumes[winner].document(key, hit, access, &mut bill))
            .transpose()?;
        Ok(Routed {
            selection: Selection {
                document,
                data: bill.data,
                key_reads: bill.routes,
                considered,
            },
            prior_probed,
            prior_won: winner != current,
        })
    }
}

#[cfg(test)]
pub(super) mod tests;
