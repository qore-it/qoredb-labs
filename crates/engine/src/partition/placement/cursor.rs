//! Connection-local replay of a fixed prefix, without keeping a read transaction open.
use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CodeReplayPage {
    pub store_id: StoreId,
    pub mode: CodePlacement,
    pub external_through: u64,
    pub external_ranges: u64,
    pub after: u64,
    pub through: u64,
    pub ranges: u64,
    pub checked_ranges: u64,
    pub pending_ranges: u64,
    pub record_bytes: u64,
    pub lookahead_ranges: u64,
    pub lookahead_bytes: u64,
    pub next: Option<u64>,
}

struct Cursor {
    layout: Option<(extent::Census, extent::Walk)>,
    target: Prefix,
    expected: Placement,
    replay: Replay,
    through: u64,
    seen: u64,
}

#[derive(Default)]
pub(crate) struct CodeReplay(Option<Box<Cursor>>);

impl CodeReplay {
    pub(crate) fn page(
        &mut self,
        store: &Store,
        after: u64,
        ranges: usize,
    ) -> Result<CodeReplayPage> {
        if !(1..=MAX_ROWS).contains(&ranges) {
            return Err(Error::Invalid("code replay ranges must be 1..=256"));
        }
        if after != 0 && self.0.as_ref().is_none_or(|p| p.through != after) {
            return Err(Error::Invalid(
                "continue code replay on the same connection or start at zero",
            ));
        }
        store.observe(|| {
            let read = store.db.begin_read().storage()?;
            let routes = marker(&read.open_table(METADATA).storage()?)?
                .ok_or(Error::Invalid("code replay requires mapped history"))?;
            let (Some(expected), Some(target)) = (routes.placement, routes.external) else {
                return Err(Error::Invalid("code replay requires mapped history"));
            };
            let info = schema::read_info(&read)?;
            if !store.tier.as_ref().is_some_and(Tier::coded)
                || routes.sealed.id != info.store_id
                || routes.sealed.through > info.head
            {
                return Err(Error::Corrupt("invalid code replay binding"));
            }
            let mut cursor = if after == 0 {
                Box::new(Cursor {
                    layout: routes.extent.map(|c| (c, extent::Walk::start(c))),
                    target,
                    expected,
                    replay: Replay::new(expected.replay_start(), 0),
                    through: 0,
                    seen: 0,
                })
            } else {
                self.0.take().expect("checked continuation")
            };
            if cursor.target.id != target.id
                || cursor.expected.mode != expected.mode
                || cursor.target.through > target.through
                || cursor.target.partitions > target.partitions
                || (cursor.target.through == target.through
                    && (cursor.target != target || cursor.expected != expected))
            {
                return Err(Error::Corrupt("coded prefix changed during replay"));
            }
            let packs = read.open_table(PACKS).storage()?;
            let page = cursor.read_page(&routes, &packs, ranges)?;
            self.0 = page.next.map(|_| cursor);
            Ok(page)
        })
    }
}

impl Cursor {
    fn read_page(
        &mut self,
        routes: &Routes,
        packs: &Table,
        ranges: usize,
    ) -> Result<CodeReplayPage> {
        let after = self.through;
        let before = self.seen;
        let mut record_bytes = 0;
        for row in packs
            .range(after + 1..=self.target.through)
            .storage()?
            .take(ranges)
        {
            let (key, raw) = row.storage()?;
            if key.value() - self.through > MAX_ROWS as u64 {
                return Err(Error::Corrupt("gap in coded replay"));
            }
            let entry = proof::Entry::parse(routes, key.value(), raw.value())?;
            if let Some((_, walk)) = &mut self.layout {
                walk.visit(key.value(), entry.loc)?;
            }
            self.replay.visit(entry.loc)?;
            record_bytes += raw.value().len() as u64;
            self.through = key.value();
            self.seen += 1;
        }
        let done = self.through == self.target.through;
        if before == self.seen
            || self.seen > self.target.partitions
            || done != (self.seen == self.target.partitions)
        {
            return Err(Error::Corrupt("incomplete coded replay"));
        }
        let (checked, extra, bytes) = if done {
            if let Some((c, walk)) = &self.layout {
                walk.finish(*c)?;
            }
            let replay = std::mem::replace(
                &mut self.replay,
                Replay::new(self.expected.replay_start(), 0),
            );
            let (placed, extra, bytes) = replay.finish(self.through, packs, routes)?;
            if placed != self.expected {
                return Err(Error::Corrupt("coded replay totals disagree"));
            }
            (self.seen, extra as u64, bytes)
        } else {
            (self.replay.checked(), 0, 0)
        };
        Ok(CodeReplayPage {
            store_id: self.target.id,
            mode: self.expected.mode,
            external_through: self.target.through,
            external_ranges: self.target.partitions,
            after,
            through: self.through,
            ranges: self.seen - before,
            checked_ranges: checked,
            pending_ranges: self.seen - checked,
            record_bytes,
            lookahead_ranges: extra,
            lookahead_bytes: bytes,
            next: (!done).then_some(self.through),
        })
    }
}
