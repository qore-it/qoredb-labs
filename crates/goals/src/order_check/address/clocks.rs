use super::*;
use serde::Serialize;

#[derive(Default, Clone, Copy, Serialize)]
pub(super) struct Work {
    pub calls: u64,
    pub bytes: u64,
    pub execute: u64,
    pub request: u64,
    pub encode: u64,
    pub consume: u64,
    pub trace: u64,
    pub total: u64,
}

impl Work {
    fn add(&mut self, e: &Exchange, t: &data::Timing) -> Result<u64> {
        let raw = e
            .response
            .as_ref()
            .ok_or_else(|| bad("missing local reply"))?;
        require(
            e.start_ns == t.start
                && e.finish_ns == t.finish
                && t.start < t.sent
                && t.sent < t.received
                && t.received < t.selected
                && t.selected < t.encoded
                && t.encoded < t.consumed
                && t.consumed < t.finish
                && t.finish <= 120_000_000_000,
            "invalid read phase order or exchange binding",
        )?;
        require(
            t.request_sha256 == sha256_hex(e.request.as_bytes())
                && t.response_sha256 == sha256_hex(raw.as_bytes()),
            "changed read transcript",
        )?;
        let bytes = (e.request.len() + raw.len()) as u64;
        self.calls += 1;
        self.bytes += bytes;
        self.request += t.received - t.start;
        self.execute += t.selected - t.received;
        self.encode += t.encoded - t.selected;
        self.consume += t.consumed - t.encoded;
        self.trace += t.finish - t.consumed;
        self.total += t.finish - t.start;
        require(
            self.request + self.execute + self.encode + self.consume + self.trace == self.total,
            "unaccounted local read time",
        )?;
        Ok(bytes)
    }
}

#[derive(Default, Clone, Copy, Serialize)]
pub(super) struct Window {
    pub view: Work,
    pub point: Work,
    pub follow: Work,
    pub ledger_ns: u64,
    pub point_bytes: u64,
    pub follow_bytes: u64,
    pub tier: bool,
}

pub(super) fn check(s: &life::Sample, x: &data::Extra, trace: &[Exchange]) -> Result<[Window; 3]> {
    let case = s.base.case;
    let mut reads = x.reads.iter();
    let mut windows = [Window::default(); 3];
    let mut start = s.base.history.start_ns;
    for (g, w) in windows.iter_mut().enumerate() {
        let step = &s.base.history.steps[g];
        let later = case.shape == Shape::Reply && g != 0;
        let h = if case.shape == Shape::Guarded && g != 0 {
            16384
        } else {
            20480
        };
        w.tier = true;
        let mut ledger = vec![];
        for e in trace
            .iter()
            .filter(|e| e.start_ns >= start && e.finish_ns <= step.read_ns)
        {
            if let Some(t) = e.vote {
                ledger.push(
                    t.ledger[1]
                        .checked_sub(t.ledger[0])
                        .ok_or_else(|| bad("reversed ledger interval"))?,
                );
            }
            let request: Value = serde_json::from_str(&e.request)?;
            let call = &request["call"];
            let (work, cap) = if call.get("Observe").is_some() {
                (&mut w.point, plan::POINT_BYTES)
            } else if call["Read"][2].get("View").is_some() {
                (&mut w.view, plan::VIEW_BYTES)
            } else if call["Read"][2].get("Follow").is_some() {
                (&mut w.follow, h)
            } else {
                continue;
            };
            let t = reads
                .next()
                .ok_or_else(|| bad("missing read observation"))?;
            w.tier &= work.add(e, t)? <= cap;
        }
        require(
            w.view.calls == if later { 9 } else { 1 }
                && w.point.calls == u64::from(later)
                && w.follow.calls == 1
                && ledger.len() == 2,
            "unmatched local call or vote",
        )?;
        w.ledger_ns = ledger[0].max(ledger[1]);
        w.follow_bytes = s.base.voters[0][g].follow_bytes;
        if later {
            w.point_bytes = s.base.voters[0][g - 1].point_bytes;
        }
        w.tier &= s.base.voters.iter().all(|v| v[g].body_bytes <= h);
        if x.arm == data::Arm::Fields {
            w.tier &= w.point_bytes <= plan::EDIT_BYTES && w.follow_bytes <= h;
        }
        start = step.end_ns;
    }
    require(reads.next().is_none(), "unused read observation")?;
    Ok(windows)
}

pub(super) fn matched(a: &data::Extra, b: &data::Extra) -> Result<()> {
    let pins = |t: &data::Timing| (t.request_sha256.clone(), t.response_sha256.clone());
    require(
        a.reads.iter().map(pins).eq(b.reads.iter().map(pins)),
        "matched read response or request bytes changed",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exchange() -> (Exchange, data::Timing) {
        let e = Exchange {
            request: "a".into(),
            response: Some("b".into()),
            start_ns: 10,
            finish_ns: 40,
            vote: None,
            cut: None,
            probing: None,
        };
        let t = data::Timing {
            start: 10,
            sent: 12,
            received: 15,
            selected: 21,
            encoded: 27,
            consumed: 34,
            finish: 40,
            request_sha256: sha256_hex(b"a"),
            response_sha256: sha256_hex(b"b"),
        };
        (e, t)
    }

    #[test]
    fn reject_rebound_bytes_or_caller_work_hidden_outside_the_trace() {
        let (e, mut t) = exchange();
        let mut w = Work::default();
        assert_eq!(w.add(&e, &t).unwrap(), 2);
        assert_eq!(
            [w.request, w.execute, w.encode, w.consume, w.trace, w.total],
            [5, 6, 6, 7, 6, 30]
        );
        t.finish += 1;
        assert!(Work::default().add(&e, &t).is_err());
        t.finish -= 1;
        t.consumed = t.encoded;
        assert!(Work::default().add(&e, &t).is_err());
        let (mut e, t) = exchange();
        e.response = Some("c".into());
        assert!(Work::default().add(&e, &t).is_err());
    }
}
