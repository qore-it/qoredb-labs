//! Single-edge impairment. Extra paths forward bytes, never substitute a donor.
use super::super::pricing::arithmetic::{add, capacity, fraction, rate};
use super::*;

#[derive(Clone, Copy)]
struct Window {
    history: u64,
    logical: u64,
    seconds: u64,
    shared: u64,
    fast: u64,
    slow: u64,
}

impl Window {
    fn read(prior: &Value) -> Result<Self> {
        let p = &prior["pricing"];
        let b = &p["budget"];
        let history = number(b, "history_bytes")?;
        let logical = number(&p["evidence"]["arm"], "logical_bytes")?;
        let seconds = number(b, "repair_seconds")?;
        let link = number(b, "link_bps")?;
        let bytes = |n, d| {
            capacity(
                fraction(link, n, d, "link provision")?,
                history,
                logical,
                seconds,
            )
        };
        Ok(Self {
            history,
            logical,
            seconds,
            shared: fraction(number(b, "shared_bps")?, 6, 5, "shared provision")?,
            fast: bytes(6, 5)?,
            slow: bytes(3, 10)?,
        })
    }
    fn rate(self, amount: u64) -> Result<u64> {
        rate(amount, self.history, self.logical, self.seconds)
    }
}

#[derive(Default)]
struct Limits {
    cases: u64,
    peak: u64,
    group: u64,
    excess: u64,
    receiver_short: u64,
    single_short: u64,
    both_short: u64,
    edge: [usize; 3],
}

impl Limits {
    fn record(
        &mut self,
        w: Window,
        links: &[[u64; 8]; 8],
        target: usize,
        held: usize,
    ) -> Result<()> {
        let cols = 2 * target..2 * target + 2;
        for src in 0..8 {
            if src / 2 == held || src / 2 == target {
                continue;
            }
            if src % 2 == 0 {
                let sum = add(
                    &[
                        links[src][cols.start],
                        links[src][cols.start + 1],
                        links[src + 1][cols.start],
                        links[src + 1][cols.start + 1],
                    ],
                    "group traffic",
                )?;
                self.group = self.group.max(sum);
            }
            for dst in cols.clone() {
                self.cases += 1;
                let load = links[src][dst];
                let send = w.fast.saturating_sub(links[src ^ 1][dst]);
                let receive = w.fast.saturating_sub(links[src][dst ^ 1]);
                let excess = load.saturating_sub(w.slow);
                if load > self.peak {
                    self.edge = [src, dst, held];
                }
                self.peak = self.peak.max(load);
                self.excess = self.excess.max(excess);
                self.receiver_short = self.receiver_short.max(excess.saturating_sub(receive));
                self.single_short = self
                    .single_short
                    .max(excess.saturating_sub(send.max(receive)));
                self.both_short = self
                    .both_short
                    .max(excess.saturating_sub(send).saturating_sub(receive));
            }
        }
        Ok(())
    }

    fn report(&self, w: Window, base: u64) -> Result<Value> {
        let extra = w.rate(self.excess)?;
        let shared = add(&[base, extra], "relayed shared traffic")?;
        let room = shared <= w.shared && self.peak <= w.fast;
        let floor = self.group.div_ceil(4);
        Ok(
            json!({"impairments":self.cases,"peak_bytes":self.peak,"peak_edge_and_held":self.edge,
            "max_group_bytes":self.group,"four_path_floor_bytes":floor,"four_path_floor_bps":w.rate(floor)?,
            "direct_fits":self.peak<=w.slow && base<=w.shared,
            "diverted_bytes":self.excess,"extra_hop_bps":extra,"shared_after_hop_bps":shared,
            "shared_fits":shared<=w.shared,"nominal_links_fit":self.peak<=w.fast,
            "receiver_shortfall_bytes":self.receiver_short,"receiver_fits":room && self.receiver_short==0,
            "best_single_shortfall_bytes":self.single_short,"best_single_fits":room && self.single_short==0,
            "both_shortfall_bytes":self.both_short,"both_fit":room && self.both_short==0,
            "group_limit_impossible":floor>w.slow}),
        )
    }
}

pub(super) fn assess(a: &Arm<'_>, terminal: &Value, prior: &Value) -> Result<Value> {
    let w = Window::read(prior)?;
    let mut verified = Limits::default();
    let mut ordinary = Limits::default();
    for t in 0..4 {
        for h in 0..4 {
            if t == h {
                continue;
            }
            verified.record(w, &native::helper_links(a, t, h, 0), t, h)?;
            ordinary.record(w, &native::helper_links(a, t, h, a.plan.roles.len()), t, h)?;
        }
    }
    ensure(
        verified.group == a.plan.group_bytes
            && w.rate(verified.peak)? == number(terminal, "link_bps")?
            && ordinary.peak == number(terminal, "ordinary_peak_bytes")?,
        "relay matrix does not reproduce the incident",
    )?;
    Ok(
        json!({"schema":"qoredb-goals/flow-relay/v1","planning_only":true,"independence_proven":false,
        "usable_shared_bps":w.shared,"normal_path_bytes":w.fast,"quarter_path_bytes":w.slow,
        "ordinary":ordinary.report(w,number(terminal,"ordinary_bps")?)?,
        "direct":verified.report(w,number(terminal,"direct_with_enrollment_bps")?)?,
        "digest":verified.report(w,number(terminal,"with_enrollment_bps")?)?,
        "assumptions":["1.5x provision, 20% reserve, terminal interruption",
            "one impaired directed edge known before transfer; all other links retain normal capacity",
            "only the impaired edge may divert payload via one sibling hop at either end; byte splitting, no framing, no recoding",
            "adds the full extra hop rate even if handback dominates; does not establish local capacity, independence, timing or price"]}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn example(x: u64, y: u64, z: u64) -> (Limits, Window) {
        let mut l = [[0; 8]; 8];
        l[0][4] = x;
        l[1][4] = y;
        l[0][5] = z;
        let w = Window {
            history: 1,
            logical: 1,
            seconds: 1,
            shared: 200,
            fast: 100,
            slow: 25,
        };
        let mut limits = Limits::default();
        limits.record(w, &l, 2, 3).unwrap();
        (limits, w)
    }

    #[test]
    fn two_independent_bypasses_fit_when_neither_alone_can() {
        let (l, w) = example(95, 65, 65);
        let r = l.report(w, 130).unwrap();
        assert_eq!(r["diverted_bytes"], 70);
        assert_eq!(r["best_single_shortfall_bytes"], 35);
        assert_eq!(r["both_fit"], true);
        assert_eq!(r["shared_after_hop_bps"], 200);
        assert_eq!(r["group_limit_impossible"], true);
        assert_eq!(l.report(w, 131).unwrap()["both_fit"], false);
    }

    #[test]
    fn correlated_load_or_one_extra_byte_can_exhaust_the_cut() {
        let (l, w) = example(96, 65, 65);
        assert_eq!(l.both_short, 1);
        assert_eq!(l.report(w, 1).unwrap()["both_fit"], false);
        let (l, w) = example(90, 0, 80);
        let r = l.report(w, 0).unwrap();
        assert_eq!(r["best_single_fits"], true);
        assert_eq!(r["receiver_fits"], false);
        assert!(l.report(w, u64::MAX).is_err());
    }
}
