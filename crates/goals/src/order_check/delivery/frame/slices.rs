use super::*;

const WIDTH: usize = 8;
const PAGE: usize = 4096;

#[cfg(test)]
mod tests;

fn digest64(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn compact_head(head: &Value) -> Result<Vec<u8>> {
    let obj = head
        .as_object()
        .ok_or_else(|| bad("invalid compact head"))?;
    require(
        obj.len() == 3
            && obj.contains_key("slot")
            && obj.contains_key("digest")
            && obj.contains_key("policy"),
        "invalid compact head fields",
    )?;
    let slot = head["slot"]
        .as_u64()
        .ok_or_else(|| bad("invalid compact head slot"))?;
    let policy = head["policy"]
        .as_u64()
        .ok_or_else(|| bad("invalid compact head policy"))?;
    let digest = head["digest"]
        .as_str()
        .ok_or_else(|| bad("invalid compact head digest"))?;
    require(
        head == &json!({"slot": slot, "digest": digest, "policy": policy}),
        "invalid compact head",
    )?;
    Ok(serde_json::to_vec(&serde_json::to_value(head)?)?)
}

fn compact_body(call: &Value) -> Result<Vec<u8>> {
    let obj = call.as_object().ok_or_else(|| bad("invalid slices call"))?;
    require(obj.len() == 1, "invalid slices call")?;
    let items = call["Slices"]
        .as_array()
        .ok_or_else(|| bad("missing slices payload"))?;
    require(items.len() == 2, "invalid slices payload")?;
    let head = compact_head(&items[0])?;
    let head_len = u16::try_from(head.len()).map_err(|_| bad("compact head exceeds field"))?;
    let slices = items[1]
        .as_object()
        .ok_or_else(|| bad("invalid slices body"))?;
    require(
        slices.len() == 3
            && slices.contains_key("lengths")
            && slices.contains_key("stamp")
            && slices.contains_key("data"),
        "invalid slices body fields",
    )?;
    let raw_lengths = items[1]["lengths"]
        .as_array()
        .ok_or_else(|| bad("invalid slice lengths"))?;
    require(raw_lengths.len() == WIDTH, "invalid slice length count")?;
    let mut lengths = [0u16; WIDTH];
    for (slot, value) in lengths.iter_mut().zip(raw_lengths) {
        let n = value.as_u64().ok_or_else(|| bad("invalid slice length"))?;
        *slot = u16::try_from(n).map_err(|_| bad("slice length exceeds field"))?;
    }
    let stamp = items[1]["stamp"]
        .as_str()
        .ok_or_else(|| bad("missing slice digest"))?;
    require(digest64(stamp), "invalid slice digest")?;
    let data = items[1]["data"]
        .as_str()
        .ok_or_else(|| bad("missing slice data"))?;
    let total = lengths.iter().try_fold(0usize, |sum, &n| {
        sum.checked_add(usize::from(n))
            .ok_or_else(|| bad("slice length overflow"))
    })?;
    require(
        total == data.len() && total > 0 && total <= 7 * PAGE,
        "invalid compact slice body size",
    )?;
    let mut at = 0usize;
    for &n in &lengths {
        let len = usize::from(n);
        require(len > 0, "empty compact slice")?;
        let end = at
            .checked_add(len)
            .ok_or_else(|| bad("compact slice overflow"))?;
        let slice = data
            .get(at..end)
            .ok_or_else(|| bad("compact slice boundary"))?;
        let parsed: Value =
            serde_json::from_str(slice).map_err(|_| bad("invalid compact slice"))?;
        require(
            serde_json::to_vec(&parsed)?.as_slice() == slice.as_bytes(),
            "noncanonical compact slice",
        )?;
        at = end;
    }
    require(at == data.len(), "compact slice lengths miss body")?;
    let padded = total.div_ceil(PAGE) * PAGE;
    let mut bytes = Vec::with_capacity(padded);
    bytes.extend_from_slice(data.as_bytes());
    bytes.resize(padded, 0);
    require(sha256_hex(&bytes) == stamp, "changed compact slice digest")?;
    let mut body = Vec::with_capacity(4 + 2 + head.len() + 2 * WIDTH + 64 + data.len());
    body.extend_from_slice(b"Q73S");
    body.extend_from_slice(&head_len.to_be_bytes());
    body.extend_from_slice(&head);
    for &n in &lengths {
        body.extend_from_slice(&n.to_be_bytes());
    }
    body.extend_from_slice(stamp.as_bytes());
    body.extend_from_slice(data.as_bytes());
    Ok(body)
}

pub(super) fn check(
    f: &data::Frame,
    path: data::Path,
    items: &[Parsed<'_>; 3],
    domain: &[u8; 16],
    generation: u64,
) -> Result<()> {
    require(path == data::Path::Push, "compact slices requires push")?;
    for (member, item) in items.iter().enumerate() {
        let responded = item.exchange.response.is_some();
        require(
            if member < 2 { responded } else { !responded },
            "wrong compact slice responder",
        )?;
    }
    let body = compact_body(&items[0].call)?;
    delivery_frames(f, path, domain, generation, &body)
}
