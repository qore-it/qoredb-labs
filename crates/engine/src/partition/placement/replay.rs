//! Verify each assignment when the forward walk reaches its recorded horizon.
use super::*;
use solver::WIDTH;

#[derive(Default, Clone, Copy)]
struct Piece {
    bytes: usize,
    code: u8,
}

impl Piece {
    fn width(self) -> usize {
        usize::from(self.code >> 4) + 1
    }
}

pub(in crate::partition) struct Replay {
    state: Placement,
    ordinal: u64,
    pending: [Piece; WIDTH],
    len: usize,
}

impl Replay {
    pub(super) fn checked(&self) -> u64 {
        self.ordinal
    }

    pub(in crate::partition) fn new(state: Placement, ordinal: u64) -> Self {
        Self {
            state,
            ordinal,
            pending: [Piece::default(); WIDTH],
            len: 0,
        }
    }

    fn piece(&self, loc: Locator) -> Result<Piece> {
        let (mode, code) = loc
            .route
            .ok_or(Error::Corrupt("missing audited assignment"))?;
        if mode != self.state.mode || usize::from(code >> 4) >= WIDTH {
            return Err(Error::Corrupt("invalid stored placement horizon"));
        }
        Ok(Piece {
            bytes: loc.len(),
            code,
        })
    }

    pub(in crate::partition) fn visit(&mut self, loc: Locator) -> Result<()> {
        let next = self.piece(loc)?;
        if self.len != 0 && self.pending[self.len - 1].width() > next.width() + 1 {
            return Err(Error::Corrupt("coded horizon moved backwards"));
        }
        self.pending[self.len] = next;
        self.len += 1;
        while self.len > 0 && self.pending[0].width() <= self.len {
            self.confirm()?;
            self.pending.copy_within(1..self.len, 0);
            self.len -= 1;
        }
        Ok(())
    }

    fn confirm(&mut self) -> Result<()> {
        let first = self.pending[0];
        let expected = if self.state.mode.limit() == 0 {
            self.state.next(self.ordinal)
        } else {
            let mut weights = [0; WIDTH];
            let visible = &mut weights[..first.width()];
            for (size, piece) in visible.iter_mut().zip(&self.pending) {
                *size = piece.bytes.div_ceil(2) as u64;
            }
            solver::choose(self.state.loads, visible)?.0
        };
        if first.code & 15 != expected {
            return Err(Error::Corrupt("unexpected coded assignment during audit"));
        }
        self.state.push(first.code, first.bytes)?;
        self.ordinal += 1;
        Ok(())
    }

    /// Only a cut through a live horizon needs records outside the walk.
    pub(in crate::partition) fn finish(
        mut self,
        key: u64,
        table: &Table,
        routes: &Routes,
    ) -> Result<(Placement, usize, u64)> {
        if self.len == 0 {
            return Ok((self.state, 0, 0));
        }
        let start = key
            .checked_add(1)
            .filter(|&v| v <= routes.sealed.through)
            .ok_or(Error::Corrupt("lost placement preview"))?;
        let mut rows = table.range(start..=routes.sealed.through).storage()?;
        let mut extra = 0;
        let mut extra_bytes = 0;
        let mut filled = self.len;
        for _ in 0..self.len {
            let width = self.pending[0].width();
            while filled < width {
                let (end, raw) = rows
                    .next()
                    .transpose()
                    .storage()?
                    .ok_or(Error::Corrupt("lost placement preview"))?;
                extra_bytes += raw.value().len() as u64;
                let bytes = if routes.external.is_some_and(|p| end.value() <= p.through) {
                    let later =
                        self.piece(proof::Entry::parse(routes, end.value(), raw.value())?.loc)?;
                    if later.width() + filled < width {
                        return Err(Error::Corrupt("coded horizon moved backwards"));
                    }
                    later.bytes
                } else {
                    routes.directory(end.value(), raw.value())?;
                    raw.value().len()
                };
                self.pending[filled] = Piece { bytes, code: 0 };
                filled += 1;
                extra += 1;
            }
            self.confirm()?;
            self.pending.copy_within(1..filled, 0);
            filled -= 1;
        }
        Ok((self.state, extra, extra_bytes))
    }
}
