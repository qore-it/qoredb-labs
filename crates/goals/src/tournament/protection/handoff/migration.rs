use super::*;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum CopyState {
    Source,
    Torn,
    Buffered,
    Protected,
    Verified,
    Published,
    ReadBack,
    Unpinned,
    Reclaimed,
}

impl CopyState {
    pub const ALL: [Self; 9] = [
        Self::Source,
        Self::Torn,
        Self::Buffered,
        Self::Protected,
        Self::Verified,
        Self::Published,
        Self::ReadBack,
        Self::Unpinned,
        Self::Reclaimed,
    ];
}

#[derive(Clone, Copy)]
pub(super) struct Move<'a> {
    pub expected: Key,
    original: Option<&'a Frame>,
    staged: Option<&'a Frame>,
    holders: u16,
    pub accepted: bool,
    pub applied: bool,
    stage: CopyState,
}

impl<'a> Move<'a> {
    pub fn new(
        frame: &'a Frame,
        destination: &'a Frame,
        mask: u16,
        accepted: bool,
        applied: bool,
        stage: CopyState,
    ) -> Self {
        let published = stage >= CopyState::ReadBack && frame == destination;
        Self {
            expected: frame.key,
            original: (stage != CopyState::Reclaimed).then_some(frame),
            staged: published.then_some(destination),
            holders: mask,
            accepted,
            applied,
            stage,
        }
    }

    fn can_retire(&self) -> bool {
        self.applied && self.accepted && self.stage >= CopyState::Unpinned && self.staged.is_some()
    }
    pub fn can_move(&self) -> bool {
        self.original.is_some() || self.can_retire()
    }

    pub fn recover(&self, reachable: u16) -> Result<Option<&'a Frame>> {
        if !self.accepted {
            return Ok(None);
        }
        if let Some(selected) = self.staged
            && reachable & HOME != 0
        {
            ensure(selected.key == self.expected, "wrong publication identity")?;
            return Ok(Some(selected));
        }
        if let Some(source) = self.original
            && self.holders & reachable != 0
        {
            ensure(source.key == self.expected, "wrong original identity")?;
            return Ok(Some(source));
        }
        Ok(None)
    }
}

pub(super) fn challenge(frame: &Frame, rival: &Frame, mask: u16) -> Result<Value> {
    use CopyState::*;
    let mut interrupted = vec![];
    let destination = frame.clone();
    for stage in CopyState::ALL {
        let transfer = Move::new(frame, &destination, mask, true, true, stage);
        let mut premature = transfer;
        premature.holders = 0;
        let unavailable = premature.recover(visible(7))?.is_none();
        ensure(
            unavailable == (stage < ReadBack) && transfer.can_retire() == (stage >= Unpinned),
            "retired an unverified or pinned source",
        )?;
        interrupted.push(json!({"stage":stage,"can_retire":transfer.can_retire(),
            "lost_if_removed":unavailable}));
    }
    let mut torn = frame.clone();
    torn.bytes.truncate(frame.bytes.len() / 2);
    let mut tail = frame.clone();
    *tail.bytes.last_mut().unwrap() ^= 1;
    let mut index = frame.clone();
    index.selected[3] += 1;
    let mut other = frame.clone();
    other.key.domain += 1;
    let mut stale = frame.clone();
    stale.key.generation -= 1;
    let mut policy = frame.clone();
    policy.key.policy -= 1;
    let mut voter = frame.clone();
    voter.key.member = 2;
    let mut refused = 0;
    for invalid in [&torn, &tail, &index, &other, &stale, &policy, &voter, rival] {
        let transfer = Move::new(frame, invalid, mask, true, true, Unpinned);
        let lost = Move::new(frame, invalid, mask, true, true, Reclaimed);
        ensure(
            (invalid.verify().is_err() || invalid.key != frame.key)
                && !transfer.can_retire()
                && lost.recover(visible(7))?.is_none(),
            "invalid source retirement",
        )?;
        refused += 1;
    }
    let cached = Move::new(frame, &destination, COMMON | VOLATILE, true, true, Source);
    ensure(
        cached.recover(visible(7))?.is_none(),
        "controller completion became durable",
    )?;
    let singleton = Move::new(frame, &destination, 4, true, true, Source);
    ensure(
        singleton.recover(visible(6))?.is_none(),
        "independent controller loss ignored",
    )?;
    Ok(
        json!({"image_sha256":frame.seal,"interruptions":interrupted,"substitutions_refused":refused,
        "single_external_copy_lost":true,"unprotected_completion_lost":true}),
    )
}

fn debt(replay: u32, missing: u32, adopt: u32) -> u32 {
    (replay | missing | adopt).count_ones()
}

pub(super) fn admission() -> Result<Value> {
    let mut rows = vec![];
    for closed in 0..=3 {
        let pending = 0xffu32 << (8 * closed);
        let prior = (1u32 << (8 * closed)) - 1;
        let mut accepted = 0;
        let mut refused = 0;
        for indexed in 0..=prior.min(255) {
            let replay = prior & 255 & !indexed;
            if debt(replay, pending, pending) <= 8 {
                accepted += 1;
            } else {
                refused += 1;
            }
        }
        let installed = debt(0, pending, pending);
        let replay_only = debt(prior, pending, pending);
        ensure(
            installed == 8 && replay_only == 8 * (closed + 1) && accepted == 1,
            "bad position accounting",
        )?;
        rows.push(
            json!({"closed":closed,"installed":installed,"replay_only":replay_only,
            "index_subsets_admitted":accepted,"index_subsets_refused":refused}),
        );
    }
    ensure(
        debt(0xff, 0xff, 0xff) == 8
            && debt(0xff, 0x100, 0) == 9
            && debt(0xff, 0xff00, 0xff00) == 16,
        "replay, catch-up and unresolved union changed",
    )?;
    Ok(Value::Array(rows))
}
