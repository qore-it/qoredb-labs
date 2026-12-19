use super::*;
use trial::Attempt;

impl Replay<'_> {
    fn page_after(&self, index: usize) -> State {
        let roles = ROLES[index];
        State {
            masks: [0, 0],
            banks: std::array::from_fn(|i| self.state.banks[i] ^ (1 << roles[i])),
            number: self.state.number + 1,
        }
    }

    pub(super) fn cut(
        &mut self,
        a: &Attempt,
        pair: &[Worker],
        index: usize,
        depth: usize,
        case: Case,
    ) -> Result<()> {
        let phases = ["Staged", "Draining", "Locked", "Published", "Serving"];
        let (result, edges, io) = match case {
            Resume => ("Published", 5, [8192, 4096]),
            Waiting | Failed => ("Unavailable", 0, [0, 0]),
            Replaced | Donor => ("Stale", 0, [0, 0]),
            Staged => ("Unavailable", 1, [0, 4096]),
            Published => ("Unavailable", 4, [8192, 4096]),
            Serving => ("Unavailable", 5, [8192, 4096]),
            Control => return Err(bad("admit schedule: control attempt")),
        };
        require(
            a.result == result
                && a.depth == depth
                && a.io == io
                && a.marks
                    .iter()
                    .map(String::as_str)
                    .eq(phases[..edges].iter().copied()),
            "admit attempt: result, phases, charge or depth",
        )?;
        let next = self.page_after(index);
        let pending = (case == Staged).then(|| sha256_hex(&self.x.page(&next)));
        if edges >= 4 {
            self.state = next;
        }
        require(
            a.marker == sha256_hex(&self.x.page(&self.state)) && a.next == pending,
            "admit marker: selected or pending page",
        )?;
        let expected = if case == Resume {
            let packs = [
                pair[0].old.ok_or_else(|| bad("admit claim: first"))?,
                pair[1].old.ok_or_else(|| bad("admit claim: second"))?,
            ];
            let files = if index == 1 { 6 } else { 4 };
            Some((packs, files, pair[0].io[1] + pair[1].io[1]))
        } else {
            None
        };
        require(a.claim == expected, "admit claim: identity, files or bytes")?;
        let old = match case {
            Resume | Serving | Donor => refusal("Stale"),
            Published => refusal("Unavailable"),
            _ => self.x.answer(0),
        };
        require(
            a.prior == old && a.fresh == (case == Resume).then(|| self.x.answer(0)),
            "admit grant: stale or missing service",
        )
    }
}

pub(super) fn cleanup(e: &Episode, reaped_b: bool) -> Result<()> {
    let partial = e.case == Failed;
    require(
        e.cleanups.len() == usize::from(partial) + usize::from(reaped_b),
        "admit cleanup: count",
    )?;
    for (j, c) in e.cleanups.iter().enumerate() {
        let failed = partial && j == 0;
        let marks = ["Claimed", "Released"]
            .into_iter()
            .chain(std::iter::repeat_n("Unlinked", if failed { 1 } else { 6 }))
            .chain((!failed).then_some("Synced"));
        require(
            c.job == usize::from(!failed)
                && c.depth == if failed { 2 } else { 1 }
                && c.result == if failed { "Unavailable" } else { "removed:6" }
                && c.io == [0, 0]
                && marks.eq(c.marks.iter().map(String::as_str)),
            "admit cleanup: failed credit or unpaid work",
        )?;
    }
    Ok(())
}
