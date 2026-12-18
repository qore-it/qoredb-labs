use super::{Result, Value, bad, require};

pub(super) fn number(value: &Value, key: &str) -> Result<u64> {
    value
        .get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("expected sector integer"))
}

pub(super) fn byte(value: &Value, key: &str) -> Result<u8> {
    let raw = number(value, key)?;
    require(raw <= u8::MAX as u64, "sector byte out of range")?;
    Ok(raw as u8)
}

pub(super) fn raw_byte(value: &Value) -> Result<u8> {
    let raw = value.as_u64().ok_or_else(|| bad("expected sector byte"))?;
    require(raw <= u8::MAX as u64, "sector byte out of range")?;
    Ok(raw as u8)
}

pub(super) fn array<'a>(value: &'a Value, key: &str) -> Result<&'a [Value]> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|items| items.as_slice())
        .ok_or_else(|| bad("missing sector array"))
}

fn hex32(value: &str) -> Result<[u8; 32]> {
    require(
        value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "invalid sector commitment",
    )?;
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[i * 2..i * 2 + 2], 16)
            .map_err(|_| bad("invalid sector commitment"))?;
    }
    Ok(out)
}

fn domain_of(cut: &Value) -> Result<[u8; 16]> {
    let raw = cut
        .get("domain")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing sector domain"))?;
    require(raw.len() == 16, "invalid sector domain")?;
    let mut out = [0u8; 16];
    for (slot, item) in out.iter_mut().zip(raw) {
        *slot = raw_byte(item)?;
    }
    Ok(out)
}

pub(super) fn base_cut(input: &Value, domain: [u8; 16]) -> Result<(u64, [u8; 32])> {
    require(number(input, "actor")? == 0, "sector actor must be zero")?;
    let base = input
        .get("base")
        .ok_or_else(|| bad("missing sector base"))?;
    require(number(base, "branch")? == 0, "sector branch must be zero")?;
    require(number(base, "policy")? == 0, "sector policy must be zero")?;
    let cut = base.get("cut").ok_or_else(|| bad("missing sector cut"))?;
    require(number(cut, "epoch")? == 1, "sector cut epoch must be one")?;
    require(domain_of(cut)? == domain, "sector cut domain differs")?;
    let through = number(cut, "through")?;
    let commitment = cut
        .get("commitment")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("missing sector commitment"))?;
    Ok((through, hex32(commitment)?))
}

pub(super) enum Choice {
    Latest,
    Effective(i64),
}

pub(super) fn choice(value: &Value) -> Result<Choice> {
    if value.as_str() == Some("Latest") {
        return Ok(Choice::Latest);
    }
    if let Some(fields) = value.as_object()
        && fields.len() == 1
        && let Some(at) = fields.get("Effective").and_then(Value::as_i64)
    {
        return Ok(Choice::Effective(at));
    }
    Err(bad("unknown sector select"))
}

pub(super) fn seen(read: &Value) -> Result<Option<((u64, u16), i64)>> {
    let value = match read.get("seen") {
        None => return Ok(None),
        Some(value) if value.is_null() => return Ok(None),
        Some(value) => value,
    };
    let parts = value.as_array().ok_or_else(|| bad("invalid sector seen"))?;
    require(parts.len() == 2, "invalid sector seen")?;
    let version = parts[0]
        .as_object()
        .ok_or_else(|| bad("invalid sector version"))?;
    require(version.len() == 2, "invalid sector version")?;
    let transaction = version
        .get("transaction")
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("invalid sector version"))?;
    let ordinal = version
        .get("ordinal")
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("invalid sector version"))?;
    require(ordinal <= u16::MAX as u64, "sector ordinal out of range")?;
    let time = parts[1]
        .as_i64()
        .ok_or_else(|| bad("invalid sector seen time"))?;
    Ok(Some(((transaction, ordinal as u16), time)))
}

pub(super) fn verdict_code(decision: &Value) -> Result<u8> {
    match decision
        .get("verdict")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("missing sector verdict"))?
    {
        "Committed" => Ok(1),
        "ReadOnly" => Ok(2),
        "Conflict" => Ok(3),
        "Exists" => Ok(4),
        _ => Err(bad("unknown sector verdict")),
    }
}
