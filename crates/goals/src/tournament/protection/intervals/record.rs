use super::{CLOSE, HANDOFF, MAX_NS, Result, SECOND, Source, Window, ensure, meter::Meter};
use serde::Deserialize;

pub(super) struct Context<'a> {
    pub row: usize,
    pub window: &'a Window,
    pub source: Source,
    pub inventory: &'a str,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Status {
    Ack,
    Refused,
    Incomplete,
}

/// Submitted bytes, issue, start of busy interval, durable completion.
#[derive(Clone, Copy, Debug, Deserialize)]
struct Span(u64, u64, u64, u64);

impl Span {
    fn add(self, m: &mut Meter, device: usize, bytes: u64, from: u64, until: u64) -> Result<u64> {
        let Self(size, issue, begin, end) = self;
        ensure(size == bytes, "unexpected duty size")?;
        ensure(
            from <= issue && issue <= begin && begin < end && end <= until,
            "inverted, unbound or out-of-order duty",
        )?;
        m.devices[device].submit(size, issue, begin, end);
        Ok(end - issue)
    }
}

// Explicit null is required for absent duties. A missing key is a recorder error.
fn nullable<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> std::result::Result<Option<T>, D::Error> {
    Option::deserialize(d)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Offer {
    inventory_sha256: String,
    source: Source,
    row: usize,
    label: String,
    pending: bool,
    late: bool,
    seq: u64,
    offered_ns: u64,
    until_ns: u64,
    cpu_ns: u64,
    missing: usize,
    replies: u8,
    status: Status,
    #[serde(deserialize_with = "nullable")]
    predecessor: Option<Span>,
    #[serde(deserialize_with = "nullable")]
    choice_ns: Option<u64>,
    votes: [Option<Span>; 3],
    #[serde(deserialize_with = "nullable")]
    terminal: Option<Span>,
}

impl Offer {
    pub(super) fn apply(&self, ctx: &Context<'_>, seq: u64, m: &mut Meter) -> Result<()> {
        let w = ctx.window;
        let missing = 1 + (seq as usize + ctx.row) % 2;
        let offered = seq * SECOND / w.count;
        let until = self.until_ns;
        let mask = 7u8 ^ (1 << missing);
        ensure(
            self.inventory_sha256 == ctx.inventory
                && self.source == ctx.source
                && self.row == ctx.row
                && self.seq == seq
                && self.offered_ns == offered
                && self.label == w.label
                && self.pending == w.pending
                && self.late == w.late
                && self.missing == missing,
            "offer schedule or setup differs",
        )?;
        ensure(
            offered < until && until <= MAX_NS && self.cpu_ns <= 4 * (until - offered),
            "invalid offer or CPU clock",
        )?;
        ensure(self.replies & !mask == 0, "unavailable responder credited")?;
        let ack = self.status == Status::Ack;
        let due = w.due(seq);
        if ack {
            ensure(
                self.replies == mask && self.cpu_ns > 0 && self.terminal.is_some() == due,
                "missing acknowledgement, CPU time or terminal duty",
            )?;
        } else {
            ensure(
                self.status != Status::Refused || self.replies != mask,
                "refused decision claims a majority",
            )?;
        }
        let mut h = 0;
        if let Some(span) = self.predecessor {
            let floor = if w.pending {
                offered
            } else {
                offered.max(m.last_end)
            };
            h = span.add(m, 0, HANDOFF, floor, until)?;
        }
        if let Some(choice) = self.choice_ns {
            ensure(
                self.predecessor.is_some_and(|s| s.3 <= choice) && choice <= until,
                "choice without a completed predecessor",
            )?;
        }
        let mut first = MAX_NS;
        let mut last = 0;
        for (i, span) in self.votes.iter().enumerate() {
            let replied = self.replies & (1 << i) != 0;
            if let Some(vote) = span {
                let choice = self
                    .choice_ns
                    .ok_or_else(|| crate::GoalError::Invalid("vote before choice".into()))?;
                ensure(
                    (i != missing || w.late)
                        && vote.1 < until
                        && self.terminal.is_none_or(|proof| vote.1 <= proof.1),
                    "unexpected vote delivery",
                )?;
                vote.add(
                    m,
                    i,
                    w.vote_bytes(),
                    choice,
                    if replied { until } else { MAX_NS },
                )?;
                if replied {
                    first = first.min(vote.1);
                    last = last.max(vote.3);
                }
            } else {
                ensure(!(replied || ack && w.late), "missing submitted vote")?;
            }
        }
        let mut c = 0;
        if let Some(span) = self.terminal {
            ensure(
                due && self.replies == mask,
                "terminal without the required pair",
            )?;
            c = span.add(m, 0, CLOSE, last, until)?;
        }
        if ack {
            // Take one joint vote span, not two serial forces or two unrelated quantiles.
            m.service_ns += h + (last - first) + c;
            m.support_ns += 2 * (h + c);
            m.status[0] += 1;
        } else if self.status == Status::Refused {
            m.status[1] += 1;
        } else {
            m.status[2] += 1;
        }
        m.cpu_ns += self.cpu_ns;
        m.latency.push(until - offered);
        m.last_end = m.last_end.max(until);
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Background {
    inventory_sha256: String,
    source: Source,
    row: usize,
    device: usize,
    seq: u32,
    begin_ns: u64,
    end_ns: u64,
}

impl Background {
    pub(super) fn apply(
        &self,
        ctx: &Context<'_>,
        device: usize,
        seq: u32,
        m: &mut Meter,
    ) -> Result<()> {
        ensure(
            self.inventory_sha256 == ctx.inventory
                && self.source == ctx.source
                && self.row == ctx.row
                && self.device == device
                && self.seq == seq
                && self.begin_ns < self.end_ns
                && self.end_ns <= MAX_NS,
            "wrong background identity, schedule or clock",
        )?;
        m.devices[device].busy.push((self.begin_ns, self.end_ns));
        Ok(())
    }
}
