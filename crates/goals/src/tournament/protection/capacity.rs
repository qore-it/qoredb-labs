use super::*;

const HORIZON: u64 = 900;
const STALL: u64 = 120;
const STAMPS: u64 = 64;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Pressure {
    pub peak_slots: u64,
    pub peak_second: u64,
    pub unpaid_slots: u64,
    pub first_refusal: Option<u64>,
    pub empty_after_stall: Option<u64>,
}

/// Conservative one-second reservation: charge arrivals before spending the tick's drain.
pub fn pressure(
    arrivals: u64,
    drain: u64,
    stall: u64,
    horizon: u64,
    capacity: u64,
) -> Result<Pressure> {
    ensure(
        (1..=1_000_000).contains(&arrivals) && horizon <= 604_800 && stall < horizon,
        "invalid queue envelope",
    )?;
    let mut out = Pressure {
        peak_slots: 0,
        peak_second: 0,
        unpaid_slots: 0,
        first_refusal: None,
        empty_after_stall: None,
    };
    for second in 1..=horizon {
        out.unpaid_slots += arrivals;
        if out.unpaid_slots > capacity && out.first_refusal.is_none() {
            out.first_refusal = Some(second);
        }
        if out.unpaid_slots > out.peak_slots {
            out.peak_slots = out.unpaid_slots;
            out.peak_second = second;
        }
        if second > stall {
            out.unpaid_slots = out.unpaid_slots.saturating_sub(drain);
            if out.unpaid_slots == 0 && out.empty_after_stall.is_none() {
                out.empty_after_stall = Some(second);
            }
        }
    }
    Ok(out)
}

#[derive(Debug, Serialize)]
pub(super) struct Queue {
    slots: u64,
    bytes: u64,
    audit_bps: u64,
    repair_bps: u64,
    drain: u64,
    peak: Pressure,
    short_stall: Pressure,
    slower: Pressure,
    smaller: Pressure,
    exhaustion: Vec<Value>,
    hold_up_ns_at_5gb_s: u64,
}

impl Queue {
    fn build(k: u64) -> Result<Self> {
        let drain = (RATE * HORIZON).div_ceil(HORIZON - STALL);
        let slots = ((STALL + 1) * k * RATE * 5).div_ceil(4);
        let bytes = slots * SLOT;
        let run = |m: u64, stock: u64, stall: u64| {
            pressure(k * RATE, k * m, stall, HORIZON, stock * 4 / 5)
        };
        let peak = run(drain, slots, STALL)?;
        let slower = run(drain - 1, slots, STALL)?;
        let smaller = run(drain, slots - 1, STALL)?;
        let short_stall = run(drain, slots, 60)?;
        ensure(
            peak.first_refusal.is_none()
                && peak.unpaid_slots == 0
                && peak.peak_second == STALL + 1
                && smaller.first_refusal == Some(STALL + 1)
                && slower.unpaid_slots > 0
                && short_stall.unpaid_slots == 0
                && short_stall.first_refusal.is_none(),
            "unverified queue boundary",
        )?;
        let mut exhaustion = vec![];
        for gb in [8u64, 16] {
            let nominal = gb * 1_000_000_000 / SLOT;
            let r = run(drain, nominal, STALL)?;
            let full_seconds = (nominal * 4 / 5) / (k * RATE);
            ensure(
                r.first_refusal == Some(full_seconds + 1),
                "queue exhaustion mismatch",
            )?;
            exhaustion.push(
                json!({"decimal_gb":gb,"slots":nominal,"full_seconds":full_seconds,
                "first_refusal":r.first_refusal}),
            );
        }
        Ok(Self {
            drain,
            slots,
            bytes,
            peak,
            short_stall,
            slower,
            smaller,
            exhaustion,
            audit_bps: slots.div_ceil(2_592_000) * SLOT,
            repair_bps: slots.div_ceil(604_800) * SLOT,
            hold_up_ns_at_5gb_s: (peak.peak_slots * SLOT).div_ceil(5),
        })
    }
}

#[derive(Debug, Serialize)]
pub(super) struct Device {
    pub starts: u64,
    pub volume: u64,
    pub writes_per_day: u64,
    pub background_starts: u64,
}

pub(super) struct Stock {
    pub path: Path,
    pub queue: Option<Queue>,
}

impl Stock {
    pub fn new(path: Path) -> Result<Self> {
        let queue = (path != Path::Append)
            .then(|| Queue::build(path.endpoint()))
            .transpose()?;
        Ok(Self { path, queue })
    }

    pub fn device(&self) -> Device {
        let foreground = 2 * RATE + RATE.div_ceil(3);
        let Some(q) = &self.queue else {
            let volume = RATE * (HANDOFF + 28_672) + RATE.div_ceil(3) * CLOSE;
            return Device {
                starts: foreground,
                volume,
                writes_per_day: volume * 86_400,
                background_starts: 0,
            };
        };
        let k = self.path.endpoint();
        let background = 2 * k * q.drain + (q.audit_bps + q.repair_bps) / SLOT;
        Device {
            starts: foreground + background,
            volume: (k * RATE + background) * SLOT,
            writes_per_day: (k * (RATE + q.drain) * SLOT + q.repair_bps) * 86_400,
            background_starts: background,
        }
    }

    pub fn load(&self) -> Load {
        let Some(q) = &self.queue else {
            return Load::default();
        };
        let k = self.path.endpoint();
        let f = self.path.fanout();
        let w = 4 * RATE * SLOT;
        let d = 4 * q.drain * SLOT;
        let (a, r) = (q.audit_bps, q.repair_bps);
        Load {
            pool: f * (w + 2 * d) + 2 * (d - w) + 3 * a + 3 * r,
            source: k * SLOT * (RATE + 2 * q.drain) + a + r,
            target: 4 * SLOT * (q.drain - RATE) + 2 * r,
            wire: r + if self.path == Path::Detached {
                3 * w + d
            } else {
                0
            },
            space: 3 * q.bytes,
            memory: 3 * (STAMPS * q.slots + 2 * SLOT),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backlog_does_not_vanish_at_end_of_stall() {
        let priced = pressure(50, 60, 2, 12, 150).unwrap();
        assert_eq!(priced.peak_slots, 150);
        assert_eq!(priced.empty_after_stall, Some(12));
        assert_eq!(priced.first_refusal, None);
        assert_eq!(pressure(50, 60, 2, 12, 149).unwrap().first_refusal, Some(3));
        assert_eq!(pressure(50, 59, 2, 12, 150).unwrap().unpaid_slots, 10);
        assert!(pressure(1, 0, 10, 10, 1).is_err());
        assert!(pressure(u64::MAX, 1, 1, 2, 1).is_err());
    }
}
