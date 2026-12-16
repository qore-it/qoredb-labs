//! Length hints live only on the maintenance lane. The authenticated locator owns the mask.
use super::*;
use solver::WIDTH;
use std::time::Instant;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CodeWindowStatus {
    pub store_id: StoreId,
    pub head: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub mode: CodePlacement,
    pub limit: u64,
    pub decisions: u64,
    pub visible_ranges: u64,
    pub preview_ranges: u64,
    pub preview_bytes: u64,
    pub max_visible: u64,
    pub max_backlog: u64,
    pub edits: u64,
    pub planning_us: u64,
    pub max_planning_us: u64,
    pub last_visible: u64,
    pub last_mask: Option<u8>,
}

#[derive(Default, Clone, Copy)]
struct Hint {
    end: u64,
    bytes: usize,
}

#[derive(Default, Clone, Copy)]
pub(crate) struct Preview {
    store: Option<StoreId>,
    hints: [Hint; WIDTH - 1],
    len: usize,
}

#[derive(Default, Clone, Copy)]
pub(crate) struct Work {
    pub next: Preview,
    pub backlog: u64,
    pub visible: u64,
    pub loaded: u64,
    pub bytes: u64,
    pub edits: u64,
    pub micros: u64,
    pub mask: u8,
}

pub(in crate::partition) struct Decision {
    pub(super) base: Option<Placement>,
    pub(in crate::partition) selection: Option<(CodePlacement, u8)>,
    pub(in crate::partition) work: Work,
}

impl Preview {
    fn consume(&mut self, end: Prefix, len: usize) -> Result<()> {
        if self.len != 0 {
            let first = self.hints[0];
            if self.store != Some(end.id) || first.end != end.through || first.bytes != len {
                return Err(Error::Corrupt("sealed placement preview changed"));
            }
            self.hints.copy_within(1..self.len, 0);
            self.len -= 1;
        }
        self.store = Some(end.id);
        Ok(())
    }
}

impl Routes {
    pub(in crate::partition) fn decide(
        &self,
        tier: &Tier,
        table: &Table,
        end: Prefix,
        len: usize,
        mut preview: Preview,
    ) -> Result<Decision> {
        let base = self.current(tier);
        let mut work = Work::default();
        let completed = end.partitions - 1;
        let selection = if let Some(state) = base {
            let mode = state.mode;
            let limit = mode.limit();
            let code = if limit == 0 {
                state.next(completed)
            } else {
                let start = Instant::now();
                let backlog = self
                    .sealed
                    .partitions
                    .checked_sub(completed)
                    .filter(|n| *n > 0)
                    .ok_or(Error::Corrupt("missing sealed placement backlog"))?;
                let visible = limit.min(backlog);
                preview.consume(end, len)?;
                let future = visible as usize - 1;
                if future < preview.len {
                    return Err(Error::Corrupt("placement preview rewound"));
                }
                let mut after = preview.hints[..preview.len]
                    .last()
                    .map_or(end.through, |h| h.end);
                if future > preview.len {
                    let start_at = after
                        .checked_add(1)
                        .ok_or(Error::Corrupt("placement preview overflow"))?;
                    for row in table
                        .range(start_at..=self.sealed.through)
                        .storage()?
                        .take(future - preview.len)
                    {
                        let (key, raw) = row.storage()?;
                        let dir = self.directory(key.value(), raw.value())?;
                        if dir.first != after + 1
                            || dir.prefix.partitions != end.partitions + preview.len as u64 + 1
                        {
                            return Err(Error::Corrupt("nonconsecutive placement preview"));
                        }
                        let bytes = raw.value().len();
                        preview.hints[preview.len] = Hint {
                            end: key.value(),
                            bytes,
                        };
                        preview.len += 1;
                        after = key.value();
                        work.loaded += 1;
                        work.bytes += bytes as u64;
                    }
                }
                if preview.len != future
                    || after > self.sealed.through
                    || (visible == backlog && after != self.sealed.through)
                {
                    return Err(Error::Corrupt("incomplete placement preview"));
                }
                let mut weights = [0; WIDTH];
                weights[0] = len.div_ceil(2) as u64;
                for (slot, hint) in weights[1..].iter_mut().zip(&preview.hints[..future]) {
                    *slot = hint.bytes.div_ceil(2) as u64;
                }
                let (mask, edits) = solver::choose(state.loads, &weights[..=future])?;
                work.next = preview;
                work.visible = visible;
                work.backlog = backlog;
                work.mask = mask;
                work.edits = edits;
                work.micros = u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX);
                mask | ((future as u8) << 4)
            };
            Some((mode, code))
        } else {
            None
        };
        Ok(Decision {
            base,
            selection,
            work,
        })
    }
}
