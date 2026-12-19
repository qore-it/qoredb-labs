//! D066: reserve transport identifiers on top of the checked D065 service.
use super::{Result, check, invalid, upstream, voter};
use crate::{
    canonical::{digest_of, sha256_hex},
    order::{dispatch, owner as data},
};
use serde::Serialize;
use serde_json::{Value, json};

pub const MEMORY: u64 = voter::RESERVED + 6 * data::DESCRIPTOR;

#[derive(Serialize)]
pub struct Budget {
    pub label: String,
    pub count: u64,
    pub turns: u64,
    pub budget_ns: u64,
    pub tag_bytes: u64,
    pub tag_ns: u64,
    pub wire_and_caller_ns: u64,
    pub local_ns: u64,
    pub order_bps: u64,
}

impl Budget {
    pub fn allowance(&self, flight: u64, step: u64) -> Option<u64> {
        let other = self.wire_and_caller_ns + self.tag_ns + self.local_ns;
        let work = (u128::from(flight) * 2 * u128::from(self.turns) + u128::from(step))
            * u128::from(self.count);
        u128::from(self.budget_ns)
            .checked_sub(work + u128::from(other))?
            .try_into()
            .ok()
    }
}

#[derive(Serialize)]
pub struct Link {
    pub gbps: u64,
    pub pending: bool,
    pub rows: Vec<Budget>,
    pub limits: Vec<Value>,
}

impl Link {
    fn limit(&self, flight: u64, step: u64) -> Result<Value> {
        let threshold = |w: &Budget| w.allowance(flight, step).map(|n| n / (w.turns * w.count));
        let worst = self
            .rows
            .iter()
            .min_by_key(|w| threshold(w))
            .ok_or_else(|| invalid("empty owner gauge"))?;
        let ceiling = threshold(worst);
        let next = ceiling.map_or(0, |x| x + 1);
        let used = |w: &Budget, d: u64| {
            w.wire_and_caller_ns
                + w.local_ns
                + w.tag_ns
                + w.count * (step + w.turns * (d + flight * 2))
        };
        check(
            ceiling.is_none_or(|x| self.rows.iter().all(|w| used(w, x) <= w.budget_ns))
                && used(worst, next) > worst.budget_ns,
            "owner price boundary failed",
        )?;
        Ok(
            json!({"flight_ns":flight,"step_ns":step,"max_round_ns":ceiling,
            "binding":worst.label,"budget_ns":worst.budget_ns,"last_used_ns":ceiling.map(|x|used(worst,x)),
            "next_ns":next,"next_used_ns":used(worst,next)}),
        )
    }
}

fn num(v: &Value, k: &str) -> Result<u64> {
    v[k].as_u64()
        .ok_or_else(|| invalid("missing dispatch charge"))
}

fn link(scan: &Value, src: &Value, pending: bool) -> Result<Link> {
    let gbps = num(scan, "gbps")?;
    check(matches!(gbps, 50 | 100), "wrong owner link")?;
    let mut rows = vec![];
    for (i, r) in scan["scan"]["rows"]
        .as_array()
        .ok_or_else(|| invalid("missing scan rows"))?
        .iter()
        .enumerate()
    {
        let count = num(r, "count")?;
        let turns = num(
            r,
            if pending {
                "grouped_rounds"
            } else {
                "rounds_before_grouping"
            },
        )?;
        let budget_ns = num(r, "budget_ns")?;
        let frames = if i < 10 {
            let steps = src["source"]["windows"][i]["steps"]
                .as_array()
                .ok_or_else(|| invalid("missing exchanges"))?;
            let sends = steps.iter().filter(|h| h["withheld"] != 0).count() + steps.len() * 2;
            check(
                count == 1 && matches!(sends, 13 | 40),
                "unexpected operation count",
            )?;
            sends as u64
        } else {
            count * 6
        };
        let tag_bytes = data::TAG * frames;
        let wire = num(r, "wire_bytes")? + tag_bytes;
        let order_bps = if count == 1 {
            (800_000_000 * wire).div_ceil(budget_ns)
        } else {
            wire
        };
        rows.push(Budget {
            label: r["label"]
                .as_str()
                .ok_or_else(|| invalid("no row label"))?
                .into(),
            count,
            turns,
            budget_ns,
            tag_bytes,
            tag_ns: frames * (8 * data::TAG).div_ceil(gbps),
            wire_and_caller_ns: num(r, "wire_ns")? + num(r, "caller_ns")?,
            local_ns: num(r, "base_local_ns")?,
            order_bps,
        });
    }
    check(rows.len() == 14, "lost dispatch row")?;
    let mut out = Link {
        gbps,
        pending,
        rows,
        limits: vec![],
    };
    for flight in [0, 500, 1000, 1500, 2000] {
        for step in [0, 16000, 32000, 646641] {
            out.limits.push(out.limit(flight, step)?);
        }
    }
    Ok(out)
}

pub struct Funding {
    pub dispatch: Value,
    pub links: Vec<Link>,
    pub report: Value,
}

pub fn space(prices: &[u8], routes: &[u8]) -> Result<Funding> {
    let plan: Value = serde_json::from_slice(data::PLAN)?;
    let previous = voter::space(prices, routes)?;
    let pin = digest_of(&previous)?;
    check(
        plan["schema"] == "qoredb-goals/owner-plan/v1"
            && plan["qualification_evidence"] == false
            && plan["protocol_sha256"] == sha256_hex(data::PROTOCOL)
            && plan["dispatch_space_sha256"] == pin
            && plan["prices_sha256"] == sha256_hex(prices)
            && plan["upstream_sha256"] == sha256_hex(routes)
            && plan["contexts"] == voter::LANES
            && plan["frame_bytes"] == voter::FRAME
            && plan["members"] == 3
            && plan["ticket_wire_bytes"] == data::TAG
            && plan["descriptor_bytes"] == data::DESCRIPTOR
            && plan["max_active_rounds"] == 1
            && plan["timeout_ms"] == data::WAIT_MS
            && plan["repetitions"] == dispatch::REPEATS,
        "changed owner assumptions",
    )?;
    let src: Value = serde_json::from_slice(prices)?;
    let old: Value = serde_json::from_slice(routes)?;
    let mut links = vec![];
    for s in previous["clocks"]["scenarios"]
        .as_array()
        .ok_or_else(|| invalid("no link menu"))?
    {
        for pending in [false, true] {
            links.push(link(s, &src, pending)?);
        }
    }
    let rate = links
        .iter()
        .flat_map(|l| &l.rows)
        .map(|w| w.order_bps)
        .max()
        .ok_or_else(|| invalid("no owner rate"))?;
    check(
        links.len() == 4 && rate > num(&old, "ordering_bps")?,
        "uncosted tickets",
    )?;
    let cold = upstream::owner::reprice(&old, rate, MEMORY)?;
    let report = json!({"schema":"qoredb-goals/owner-space/v1","plan":plan,"plan_sha256":sha256_hex(data::PLAN),
        "prior_sha256":pin,"order_bps":rate,"additional_reserved_bytes":MEMORY,"links":links,
        "cold":cold,"hardware_verified":false,"qualification_evidence":false,"deployment_authorized":false});
    Ok(Funding {
        dispatch: previous,
        links,
        report,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_weakest_row_must_also_fund_the_correlation_tags() {
        let w = Budget {
            label: "Reply:2".into(),
            count: 1,
            turns: 14,
            budget_ns: 120832,
            tag_bytes: 640,
            tag_ns: 80,
            wire_and_caller_ns: 20640,
            local_ns: 19800,
            order_bps: 387400689,
        };
        assert_eq!(w.allowance(1000, 32000), Some(20312));
        assert_eq!(w.allowance(2000, 32000), None);
        let l = Link {
            gbps: 100,
            pending: false,
            rows: vec![w],
            limits: vec![],
        };
        assert_eq!(l.limit(1000, 32000).unwrap()["max_round_ns"], 1450);
        assert_eq!(l.limit(2000, 32000).unwrap()["next_ns"], 0);
    }
}
