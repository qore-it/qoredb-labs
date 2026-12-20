//! Independent D067 compact physical frame verifier.
use super::*;

mod slices;
#[cfg(test)]
mod tests;

const HEADER: usize = 64;
const REPLY: usize = 160;
const OFFER_FRAME: usize = 104;
const TERM: u64 = 2;

const DATA: &[u8] = &[5];
const NOTICE: &[u8] = &[3];
const NOTICE_GET_DATA: &[u8] = &[3, 4, 5];

struct Parsed<'a> {
    member: u8,
    exchange: &'a order::Exchange,
    config: Value,
    domain: [u8; 16],
    generation: u64,
    call: Value,
}

struct StatusBin {
    slot: u64,
    policy: u64,
    digest: [u8; 32],
    volumes: [[u8; 16]; 2],
}

fn unhex32(s: &str) -> Result<[u8; 32]> {
    let bytes = s.as_bytes();
    require(
        bytes.len() == 64
            && bytes
                .iter()
                .all(|c| matches!(*c, b'0'..=b'9' | b'a'..=b'f')),
        "invalid hex digest",
    )?;
    let nibble = |c: u8| {
        if c <= b'9' { c - b'0' } else { c - b'a' + 10 }
    };
    let mut out = [0u8; 32];
    for (i, pair) in bytes.as_chunks::<2>().0.iter().enumerate() {
        out[i] = (nibble(pair[0]) << 4) | nibble(pair[1]);
    }
    Ok(out)
}

fn parse_config(value: &Value) -> Result<(Value, [u8; 16], u64)> {
    let obj = value.as_object().ok_or_else(|| bad("invalid config"))?;
    require(
        obj.len() == 4
            && obj.contains_key("domain")
            && obj.contains_key("generation")
            && obj.contains_key("design")
            && obj.contains_key("placement"),
        "invalid config fields",
    )?;
    let raw_domain = value["domain"]
        .as_array()
        .ok_or_else(|| bad("invalid domain"))?;
    require(raw_domain.len() == 16, "invalid domain")?;
    let mut domain = [0u8; 16];
    for (i, item) in raw_domain.iter().enumerate() {
        let n = item.as_u64().ok_or_else(|| bad("invalid domain"))?;
        domain[i] = u8::try_from(n).map_err(|_| bad("invalid domain"))?;
    }
    let generation = value["generation"]
        .as_u64()
        .ok_or_else(|| bad("invalid generation"))?;
    require(
        value["design"].as_str() == Some("Complete"),
        "invalid design",
    )?;
    require(
        value["placement"] == json!([10, 20, 30]),
        "invalid placement",
    )?;
    let canonical = json!({
        "domain": domain,
        "generation": generation,
        "design": "Complete",
        "placement": [10, 20, 30]
    });
    require(value == &canonical, "invalid config")?;
    Ok((canonical, domain, generation))
}

fn parse_request(exchange: &order::Exchange) -> Result<Parsed<'_>> {
    let req: Value = serde_json::from_str(&exchange.request)?;
    let (config, domain, generation) = parse_config(&req["config"])?;
    let member = u8::try_from(
        req["member"]
            .as_u64()
            .ok_or_else(|| bad("missing request member"))?,
    )
    .map_err(|_| bad("invalid request member"))?;
    require(member < 3, "invalid request member")?;
    let call = &req["call"];
    require(!call.is_null(), "missing request call")?;
    require(
        req == json!({
            "config": &config,
            "member": member,
            "term": TERM,
            "call": call
        }),
        "invalid request envelope",
    )?;
    Ok(Parsed {
        member,
        exchange,
        config,
        domain,
        generation,
        call: call.clone(),
    })
}

fn header(
    opcode: u8,
    member: u8,
    domain: &[u8; 16],
    generation: u64,
    f: &data::Frame,
) -> [u8; HEADER] {
    let mut h = [0u8; HEADER];
    h[0..4].copy_from_slice(b"QD67");
    h[4] = opcode;
    h[5] = member;
    h[6] = 1;
    h[8..24].copy_from_slice(domain);
    h[24..32].copy_from_slice(&generation.to_be_bytes());
    h[32..35].copy_from_slice(&[10, 20, 30]);
    h[40..48].copy_from_slice(&TERM.to_be_bytes());
    h[48..56].copy_from_slice(&f.session.to_be_bytes());
    h[56..64].copy_from_slice(&f.sequence.to_be_bytes());
    h
}

fn parse_volumes(value: &Value) -> Result<[[u8; 16]; 2]> {
    let items = value.as_array().ok_or_else(|| bad("invalid volumes"))?;
    require(items.len() == 2, "invalid volumes")?;
    let mut out = [[0u8; 16]; 2];
    for (i, item) in items.iter().enumerate() {
        let bytes = item.as_array().ok_or_else(|| bad("invalid volume"))?;
        require(bytes.len() == 16, "invalid volume")?;
        for (j, byte) in bytes.iter().enumerate() {
            let n = byte.as_u64().ok_or_else(|| bad("invalid volume byte"))?;
            out[i][j] = u8::try_from(n).map_err(|_| bad("invalid volume byte"))?;
        }
    }
    Ok(out)
}

fn parse_status(status: &Value, member: u8, config: &Value) -> Result<StatusBin> {
    let obj = status.as_object().ok_or_else(|| bad("invalid status"))?;
    require(obj.len() == 6, "invalid status fields")?;
    let head = &status["head"];
    let head_obj = head.as_object().ok_or_else(|| bad("invalid status head"))?;
    require(head_obj.len() == 3, "invalid status head fields")?;
    let slot = head["slot"]
        .as_u64()
        .ok_or_else(|| bad("missing head slot"))?;
    let policy = head["policy"]
        .as_u64()
        .ok_or_else(|| bad("missing head policy"))?;
    let digest_str = head["digest"]
        .as_str()
        .ok_or_else(|| bad("missing head digest"))?;
    let digest = unhex32(digest_str)?;
    require(
        head == &json!({
            "slot": slot,
            "digest": digest_str,
            "policy": policy
        }),
        "invalid head fields",
    )?;
    let volumes = parse_volumes(&status["volumes"])?;
    require(
        status
            == &json!({
                "config": config,
                "member": member,
                "term": TERM,
                "head": head,
                "accepted": null,
                "volumes": &volumes
            }),
        "invalid status fields",
    )?;
    Ok(StatusBin {
        slot,
        policy,
        digest,
        volumes,
    })
}

fn reply(
    raw: &str,
    member: u8,
    config: &Value,
    domain: &[u8; 16],
    generation: u64,
    f: &data::Frame,
) -> Result<Vec<u8>> {
    let resp: Value = serde_json::from_str(raw)?;
    let value = &resp["value"]["Ok"];
    require(!value.is_null(), "missing status response")?;
    require(
        resp == json!({
            "member": member,
            "config": config,
            "term": TERM,
            "value": {"Ok": value}
        }),
        "invalid status response envelope",
    )?;
    let obj = value
        .as_object()
        .ok_or_else(|| bad("invalid status value"))?;
    require(obj.len() == 1, "invalid status value")?;
    let statuses = value["Status"]
        .as_array()
        .ok_or_else(|| bad("missing status"))?;
    require(statuses.len() == 2, "invalid status value")?;
    let replayed = statuses[1]
        .as_u64()
        .ok_or_else(|| bad("invalid replayed slot"))?;
    let parsed = parse_status(&statuses[0], member, config)?;
    let mut out = Vec::with_capacity(REPLY);
    out.extend_from_slice(&header(2, member, domain, generation, f));
    out.extend_from_slice(&parsed.slot.to_be_bytes());
    out.extend_from_slice(&parsed.policy.to_be_bytes());
    out.extend_from_slice(&parsed.digest);
    out.extend_from_slice(&parsed.volumes[0]);
    out.extend_from_slice(&parsed.volumes[1]);
    out.extend_from_slice(&replayed.to_be_bytes());
    out.extend_from_slice(&[0u8; 8]);
    debug_assert_eq!(out.len(), REPLY);
    Ok(out)
}

fn inspect(
    f: &data::Frame,
    items: &[Parsed<'_>; 3],
    config: &Value,
    domain: &[u8; 16],
    generation: u64,
) -> Result<()> {
    require(
        f.copied == 0 && f.requested == 0 && f.body_bytes == 0 && f.body_sha256.is_none(),
        "unexpected inspect body or copy",
    )?;
    let mut replies = Vec::with_capacity(2);
    for (member, item) in items[..2].iter().enumerate() {
        let exchange = item.exchange;
        let raw = exchange
            .response
            .as_ref()
            .ok_or_else(|| bad("missing voter response"))?;
        replies.push(reply(raw, member as u8, config, domain, generation, f)?);
    }
    require(
        items[2].exchange.response.is_none(),
        "withheld member replied",
    )?;
    let mut transcript = Vec::with_capacity(3 * HEADER + 2 * REPLY);
    for member in 0..3 {
        transcript.extend_from_slice(&header(1, member as u8, domain, generation, f));
    }
    for raw in &replies {
        transcript.extend_from_slice(raw);
    }
    require(
        f.digest == sha256_hex(&transcript),
        "inspect frame digest changed",
    )?;
    Ok(())
}

fn call_body(exchange: &order::Exchange, call: &Value) -> Result<Vec<u8>> {
    let (_, suffix) = exchange
        .request
        .rsplit_once(",\"call\":")
        .ok_or_else(|| bad("noncanonical call wrapper"))?;
    let body = suffix
        .strip_suffix('}')
        .ok_or_else(|| bad("missing wrapper end"))?;
    let parsed: Value = serde_json::from_str(body)?;
    require(&parsed == call, "call body mismatch")?;
    Ok(body.as_bytes().to_vec())
}

fn delivery_frames(
    f: &data::Frame,
    path: data::Path,
    domain: &[u8; 16],
    generation: u64,
    body: &[u8],
) -> Result<()> {
    require(
        !body.is_empty() && body.len() <= 65_536,
        "invalid offer body size",
    )?;
    let byte_count = body.len() as u64;
    require(f.body_bytes == byte_count, "changed offer byte count")?;
    let digest_hex = sha256_hex(body);
    require(
        f.body_sha256.as_deref() == Some(digest_hex.as_str()),
        "changed offer digest",
    )?;
    let digest = unhex32(&digest_hex)?;
    let (ops, copied, requested): ([&[u8]; 3], u8, u8) = match path {
        data::Path::Push if body.starts_with(b"Q73S") => ([&[6], DATA, DATA], 6, 0),
        data::Path::Push => ([DATA, DATA, DATA], 7, 0),
        data::Path::FetchEarly => ([DATA, NOTICE_GET_DATA, NOTICE], 3, 2),
        data::Path::FetchLate => ([DATA, NOTICE_GET_DATA, NOTICE_GET_DATA], 7, 6),
        data::Path::Resident => return Err(bad("resident path has no compact frames")),
    };
    require(
        f.copied == copied && f.requested == requested,
        "changed delivery masks",
    )?;
    let frames: usize = ops.iter().map(|list| list.len()).sum();
    let mut transcript = Vec::with_capacity(frames * OFFER_FRAME);
    for (member, list) in ops.iter().enumerate() {
        for &opcode in *list {
            transcript.extend_from_slice(&header(opcode, member as u8, domain, generation, f));
            transcript.extend_from_slice(&byte_count.to_be_bytes());
            transcript.extend_from_slice(&digest);
        }
    }
    require(
        f.digest == sha256_hex(&transcript),
        "offer frame digest changed",
    )?;
    Ok(())
}

fn offer(
    f: &data::Frame,
    path: data::Path,
    items: &[Parsed<'_>; 3],
    domain: &[u8; 16],
    generation: u64,
) -> Result<()> {
    let mut bodies: [Vec<u8>; 3] = std::array::from_fn(|_| Vec::new());
    for (member, item) in items.iter().enumerate() {
        let responded = item.exchange.response.is_some();
        require(
            if member < 2 { responded } else { !responded },
            "wrong offer responder",
        )?;
        bodies[member] = call_body(item.exchange, &item.call)?;
    }
    require(
        bodies[0] == bodies[1] && bodies[1] == bodies[2],
        "changed offer body",
    )?;
    delivery_frames(f, path, domain, generation, &bodies[0])
}

pub(super) fn check(f: &data::Frame, path: data::Path, entries: &[&order::Exchange]) -> Result<()> {
    require(f.retired == 7, "invalid retired count")?;
    require(
        f.session != 0 && f.sequence != 0,
        "zero frame session or sequence",
    )?;
    match path {
        data::Path::Resident => return Err(bad("resident path has no compact frames")),
        data::Path::Push | data::Path::FetchEarly | data::Path::FetchLate => {}
    }
    require(entries.len() == 3, "expected three exchanges")?;
    let mut slots: [Option<Parsed<'_>>; 3] = [None, None, None];
    for exchange in entries {
        let parsed = parse_request(exchange)?;
        let slot = parsed.member as usize;
        require(slots[slot].is_none(), "duplicate request member")?;
        slots[slot] = Some(parsed);
    }
    let a = slots[0].take().ok_or_else(|| bad("missing member 0"))?;
    let b = slots[1].take().ok_or_else(|| bad("missing member 1"))?;
    let c = slots[2].take().ok_or_else(|| bad("missing member 2"))?;
    let items = [a, b, c];
    require(
        items.iter().all(|p| p.config == items[0].config),
        "changed request config",
    )?;
    require(
        items.iter().all(|p| p.call == items[0].call),
        "changed request call",
    )?;
    let config = &items[0].config;
    let domain = items[0].domain;
    let generation = items[0].generation;
    if items[0].call == json!("Inspect") {
        inspect(f, &items, config, &domain, generation)
    } else {
        let known = items[0]
            .call
            .as_object()
            .is_some_and(|o| o.len() == 1 && (o.contains_key("Offer") || o.contains_key("Slices")));
        require(known, "unknown delivery call")?;
        if items[0].call.get("Slices").is_some() {
            return slices::check(f, path, &items, &domain, generation);
        }
        offer(f, path, &items, &domain, generation)
    }
}
