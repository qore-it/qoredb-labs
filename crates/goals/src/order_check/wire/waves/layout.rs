use super::*;
use crate::order_check::history::Run;
use qoredb_goals::canonical::sha256_hex;

pub(super) fn first_nonce(shape: Shape) -> u64 {
    let starts = if shape == Shape::Reply {
        WIDTH
    } else {
        3 * WIDTH
    };
    (2 + starts) as u64
}

pub(super) fn is_view(call: &Value) -> bool {
    call.get("Read")
        .and_then(Value::as_array)
        .and_then(|read| read.get(2))
        .is_some_and(|query| query.get("View").is_some())
}

pub(super) fn slices(run: &Run) -> Result<(Value, u64)> {
    require(run.inputs.len() == WIDTH, "wrong slice count")?;
    let mut canonical = Vec::with_capacity(WIDTH);
    let mut lengths = [0u16; WIDTH];
    let mut data = String::new();
    for (i, input) in run.inputs.iter().enumerate() {
        let slice = serde_json::to_string(input)?;
        lengths[i] = u16::try_from(slice.len()).map_err(|_| bad("slice exceeds length field"))?;
        data.push_str(&slice);
        canonical.push(slice);
    }
    let mut at = 0usize;
    for (slice, length) in canonical.iter().zip(lengths) {
        let end = at
            .checked_add(usize::from(length))
            .ok_or_else(|| bad("slice boundary overflow"))?;
        require(
            end == at + slice.len() && data.get(at..end) == Some(slice.as_str()),
            "slice boundary or canonical form changed",
        )?;
        at = end;
    }
    require(at == data.len(), "slice lengths do not cover the body")?;
    let padded = data
        .len()
        .checked_add(4095)
        .ok_or_else(|| bad("padded body overflow"))?
        / 4096
        * 4096;
    let mut bytes = data.as_bytes().to_vec();
    bytes.resize(padded, 0);
    let stamp = sha256_hex(&bytes);
    let call = json!({"Slices":[&run.parent,{"lengths":lengths,"stamp":stamp,"data":data}]});
    Ok((call, padded as u64))
}

pub(super) fn slices_bound(p: &Pair, config: &Value, padded_body: u64) -> Result<()> {
    let request = request_len(p, config)?;
    let limit = padded_body
        .checked_add(4096)
        .and_then(|value| value.checked_add(104))
        .ok_or_else(|| bad("offer reservation overflow"))?;
    require(
        request
            .checked_add(4)
            .and_then(|value| value.checked_add(16))
            .is_some_and(|frames| frames <= limit),
        "slice request exceeds the padded offer reservation",
    )
}

pub(super) fn grant(
    r: &mut Replay<'_>,
    g: usize,
    call: &Value,
    answer: &Value,
    deadline: u64,
) -> Result<()> {
    let read = call
        .get("Read")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("joined view requires a read call"))?;
    require(
        read.len() == 3 && read[1] == json!(0) && read[2] == json!({"View":[0,null]}),
        "joined view changed actor, branch or query",
    )?;
    let head = &read[0];
    let view = answer
        .get("Answer")
        .and_then(|value| value.get("View"))
        .ok_or_else(|| bad("missing joined view answer"))?;
    require(
        *answer == json!({"Answer":{"View":view}}),
        "joined view answer shape changed",
    )?;
    let nonce = r.nonce;
    r.nonce = r
        .nonce
        .checked_add(1)
        .ok_or_else(|| bad("grant nonce overflow"))?;
    let expected = json!({"Grant":[head,0,0,nonce]});
    for p in r.take(3, deadline)? {
        plain(p, 0)?;
        require(
            p.call == expected,
            "missing joined view grant or omitted barrier",
        )?;
        require(
            request_len(p, r.config)?
                .checked_add(4)
                .and_then(|value| value.checked_add(16))
                .is_some_and(|frames| frames <= 384),
            "grant request exceeds the 384 B modeled frame",
        )?;
        if p.member == 2 {
            require(p.reply.is_null(), "withheld member answered a join")?;
            continue;
        }
        require(p.member < 2, "invalid joined view member")?;
        let status = p
            .reply
            .get("Granted")
            .and_then(Value::as_array)
            .and_then(|items| items.first())
            .ok_or_else(|| bad("missing granted storage state"))?;
        r.status(p, status, g)?;
        require(
            p.reply == json!({"Granted":[status,0,nonce,view]}),
            "changed granted view, state or nonce",
        )?;
        require(
            response_len(p, r.config)?
                .checked_add(4)
                .and_then(|value| value.checked_add(16))
                .is_some_and(|frames| frames <= 1280),
            "grant reply exceeds the 1280 B modeled frame",
        )?;
    }
    Ok(())
}

fn request_len(p: &Pair, config: &Value) -> Result<u64> {
    let request = json!({"config":config,"member":p.member,"term":2,"call":p.call});
    Ok(serde_json::to_vec(&request)?.len() as u64)
}

fn response_len(p: &Pair, config: &Value) -> Result<u64> {
    let response = json!({"member":p.member,"config":config,"term":2,"value":{"Ok":p.reply}});
    Ok(serde_json::to_vec(&response)?.len() as u64)
}

#[cfg(test)]
mod tests;
