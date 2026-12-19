//! Bound each framed hop charge from the scalar history and call payloads.
use super::expect::{self, CalledHop};
use super::*;
use qoredb_goals::convergence::finite::evidence::Hop;

// Each of the 32 random owner bytes can add two decimal digits over zero.
const OWNER_SLACK: u64 = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Bound {
    pub min: u64,
    pub max: u64,
}

impl Bound {
    fn exact(value: u64) -> Self {
        Self {
            min: value,
            max: value,
        }
    }
}

pub(super) struct HopBounds {
    pub kind: &'static str,
    pub request: Bound,
    pub response: Bound,
    pub withheld: Bound,
    pub local: Bound,
}

fn add(a: u64, b: u64) -> Result<u64> {
    a.checked_add(b).ok_or_else(|| bad("packet size overflow"))
}

fn request_frame(member: usize, cfg: &Value, call: &Value) -> Result<u64> {
    let len = serde_json::to_vec(&json!({
        "config":cfg,"member":member,"term":2,"call":call
    }))?
    .len() as u64;
    add(len, 4)
}

fn reply_frame(member: usize, cfg: &Value, value: &Value) -> Result<u64> {
    let len = serde_json::to_vec(&json!({
        "member":member,"config":cfg,"term":2,"value":{"Ok":value}
    }))?
    .len() as u64;
    add(len, 4)
}

fn owner_range(base: u64) -> Result<Bound> {
    Ok(Bound {
        min: base,
        max: add(base, OWNER_SLACK)?,
    })
}

fn status_zero(cfg: &Value, member: usize, head: &Value) -> Value {
    let zero = Value::Array(vec![json!(0); 16]);
    let owners = Value::Array(vec![zero.clone(), zero]);
    json!({
        "config":cfg,"member":member,"term":2,"head":head,"accepted":null,"volumes":owners
    })
}

fn head_for(expected: &history::waves::Expected, status_g: usize) -> Result<&Value> {
    if status_g == 0 {
        let run = expected
            .runs
            .first()
            .ok_or_else(|| bad("missing initial run"))?;
        Ok(&run.parent)
    } else {
        let run = expected
            .runs
            .get(status_g - 1)
            .ok_or_else(|| bad("missing prior run"))?;
        Ok(&run.tip)
    }
}

fn read_bounds(
    kind: &'static str,
    expected: &history::waves::Expected,
    cfg: &Value,
    status_g: usize,
    call: &Value,
    answer: &Value,
) -> Result<HopBounds> {
    let inspect = json!("Inspect");
    let head = head_for(expected, status_g)?;
    let req1 = request_frame(1, cfg, &inspect)?;
    let withheld = request_frame(2, cfg, &inspect)?;
    let status1 = status_zero(cfg, 1, head);
    let response = owner_range(reply_frame(1, cfg, &json!({"Status":[status1,0]}))?)?;
    let req0 = request_frame(0, cfg, &inspect)?;
    let status0 = status_zero(cfg, 0, head);
    let reply0 = reply_frame(0, cfg, &json!({"Status":[status0,0]}))?;
    let data_req = request_frame(0, cfg, call)?;
    let data_resp = reply_frame(0, cfg, answer)?;
    let local_base = add(add(req0, reply0)?, add(data_req, data_resp)?)?;
    Ok(HopBounds {
        kind,
        request: Bound::exact(req1),
        response,
        withheld: Bound::exact(withheld),
        local: owner_range(local_base)?,
    })
}

fn control_bounds(
    hop: &CalledHop,
    expected: &history::waves::Expected,
    cfg: &Value,
    ordinal: usize,
) -> Result<HopBounds> {
    let run = expected
        .runs
        .get(ordinal)
        .ok_or_else(|| bad("missing expected run"))?;
    match hop.kind {
        "Offer" => {
            let req1 = request_frame(1, cfg, &hop.call)?;
            let withheld = request_frame(2, cfg, &hop.call)?;
            let token = expected
                .offers
                .get(ordinal)
                .ok_or_else(|| bad("missing expected offer"))?;
            let head = head_for(expected, ordinal)?;
            let status1 = status_zero(cfg, 1, head);
            let value1 = json!({"Offered":[status1,token,&run.plan["work"]]});
            let response = owner_range(reply_frame(1, cfg, &value1)?)?;
            let req0 = request_frame(0, cfg, &hop.call)?;
            let status0 = status_zero(cfg, 0, head);
            let value0 = json!({"Offered":[status0,token,&run.plan["work"]]});
            let reply0 = reply_frame(0, cfg, &value0)?;
            Ok(HopBounds {
                kind: hop.kind,
                request: Bound::exact(req1),
                response,
                withheld: Bound::exact(withheld),
                local: owner_range(add(req0, reply0)?)?,
            })
        }
        "Publish" => {
            let req1 = request_frame(1, cfg, &hop.call)?;
            let req0 = request_frame(0, cfg, &hop.call)?;
            let value = json!({"Certified":[&run.tip,&run.plan]});
            let resp1 = reply_frame(1, cfg, &value)?;
            let resp0 = reply_frame(0, cfg, &value)?;
            Ok(HopBounds {
                kind: hop.kind,
                request: Bound::exact(req1),
                response: Bound::exact(resp1),
                withheld: Bound::exact(0),
                local: Bound::exact(add(req0, resp0)?),
            })
        }
        "LearnRun" => {
            let req1 = request_frame(1, cfg, &hop.call)?;
            let req0 = request_frame(0, cfg, &hop.call)?;
            let value = json!({"Closed":[&run.tip,&run.receipts]});
            let resp1 = reply_frame(1, cfg, &value)?;
            let resp0 = reply_frame(0, cfg, &value)?;
            Ok(HopBounds {
                kind: hop.kind,
                request: Bound::exact(req1),
                response: Bound::exact(resp1),
                withheld: Bound::exact(0),
                local: Bound::exact(add(req0, resp0)?),
            })
        }
        _ => Err(bad("unknown control hop kind")),
    }
}

pub(super) fn window_bounds(
    shape: order::wave::Shape,
    expected: &history::waves::Expected,
    cfg: &Value,
    ordinal: usize,
) -> Result<Vec<HopBounds>> {
    let mut bounds = Vec::new();
    for call in expect::pre_calls(shape, expected, ordinal)? {
        let answer = call
            .answer
            .as_ref()
            .ok_or_else(|| bad("missing read answer"))?;
        bounds.push(read_bounds(
            call.kind, expected, cfg, ordinal, &call.call, answer,
        )?);
    }
    for call in expect::post_calls(expected, ordinal)? {
        match call.kind {
            "View" | "Follow" => {
                let answer = call
                    .answer
                    .as_ref()
                    .ok_or_else(|| bad("missing read answer"))?;
                bounds.push(read_bounds(
                    call.kind,
                    expected,
                    cfg,
                    ordinal + 1,
                    &call.call,
                    answer,
                )?);
            }
            _ => bounds.push(control_bounds(&call, expected, cfg, ordinal)?),
        }
    }
    Ok(bounds)
}

fn check(value: u64, bound: Bound, field: &str) -> Result<()> {
    require(
        bound.min <= bound.max && bound.min <= value && value <= bound.max,
        &format!("changed {field} charge"),
    )
}

pub(super) fn check_hops(steps: &[Hop], bounds: &[HopBounds]) -> Result<()> {
    require(steps.len() == bounds.len(), "wrong hop count")?;
    for (hop, bound) in steps.iter().zip(bounds) {
        require(hop.kind.as_str() == bound.kind, "changed hop kind")?;
        check(hop.request, bound.request, "request")?;
        check(hop.response, bound.response, "response")?;
        check(hop.withheld, bound.withheld, "withheld")?;
        check(hop.local, bound.local, "local")?;
    }
    Ok(())
}
