use super::*;

const MAGIC: &[u8; 4] = b"QD67";
const REQUEST: u8 = 1;
const REPLY: u8 = 2;
const DIGEST_BYTES: usize = 32;
const DIGEST_HEX: usize = 64;

#[cfg(test)]
mod tests;

pub(super) fn header(
    template: &Packet,
    member: u8,
    session: u64,
    round: u64,
    opcode: u8,
) -> Result<[u8; 64]> {
    template.config.check()?;
    if template.member >= 3
        || member >= 3
        || template.term == 0
        || session == 0
        || round == 0
        || !(1..=5).contains(&opcode)
    {
        return Err(Failure::Invalid);
    }
    let config = template.config;
    let mut bytes = [0u8; 64];
    bytes[..4].copy_from_slice(MAGIC);
    bytes[4] = opcode;
    bytes[5] = member;
    bytes[6] = design_byte(config.design);
    bytes[7] = 0;
    bytes[8..24].copy_from_slice(&config.domain.0);
    bytes[24..32].copy_from_slice(&config.generation.to_be_bytes());
    bytes[32..35].copy_from_slice(&config.placement);
    bytes[40..48].copy_from_slice(&template.term.to_be_bytes());
    bytes[48..56].copy_from_slice(&session.to_be_bytes());
    bytes[56..64].copy_from_slice(&round.to_be_bytes());
    Ok(bytes)
}

pub(super) fn inspect(request: &[u8; 64]) -> Result<Packet> {
    if request[..4] != MAGIC[..]
        || request[4] != REQUEST
        || request[7] != 0
        || request[35..40].iter().any(|&byte| byte != 0)
    {
        return Err(Failure::Invalid);
    }
    let config = Config {
        domain: StoreId(request[8..24].try_into().map_err(|_| Failure::Invalid)?),
        generation: word(request, 24),
        design: parse_design(request[6])?,
        placement: [request[32], request[33], request[34]],
    };
    config.check()?;
    let member = request[5];
    let term = word(request, 40);
    let session = word(request, 48);
    let round = word(request, 56);
    if member >= 3 || term == 0 || session == 0 || round == 0 {
        return Err(Failure::Invalid);
    }
    Ok(Packet {
        config,
        member,
        term,
        call: Call::Inspect,
    })
}

pub(super) fn reply(request: &[u8; 64], response: &Response) -> Result<Option<[u8; 160]>> {
    let packet = inspect(request)?;
    if response.member != packet.member
        || response.config != packet.config
        || response.term != packet.term
    {
        return Err(Failure::Invalid);
    }
    let Ok(Value::Status(status, replayed)) = &response.value else {
        return Ok(None);
    };
    if status.config != packet.config
        || status.member != packet.member
        || status.term != packet.term
    {
        return Err(Failure::Invalid);
    }
    let digest = raw_digest(&status.head.digest)?;
    let Some(volumes) = status.volumes else {
        return Ok(None);
    };
    if status.accepted.is_some()
        || status.enrollment.is_some()
        || status.bands.is_some()
        || status.body_log.is_some()
        || status.catalog.is_some()
    {
        return Ok(None);
    }
    let mut bytes = [0u8; 160];
    bytes[..64].copy_from_slice(request);
    bytes[4] = REPLY;
    bytes[64..72].copy_from_slice(&status.head.slot.to_be_bytes());
    bytes[72..80].copy_from_slice(&status.head.policy.to_be_bytes());
    bytes[80..112].copy_from_slice(&digest);
    bytes[112..128].copy_from_slice(&volumes[0].0);
    bytes[128..144].copy_from_slice(&volumes[1].0);
    bytes[144..152].copy_from_slice(&replayed.to_be_bytes());
    bytes[152..160].fill(0);
    Ok(Some(bytes))
}

pub(super) fn receive(request: &[u8; 64], bytes: &[u8; 160]) -> Result<Response> {
    let packet = inspect(request)?;
    let mut expected = *request;
    expected[4] = REPLY;
    if bytes[..64] != expected[..] || bytes[152..160].iter().any(|&byte| byte != 0) {
        return Err(Failure::Invalid);
    }
    let head = Head {
        slot: word(bytes, 64),
        policy: word(bytes, 72),
        digest: text_digest(&bytes[80..112]),
    };
    let mut left = [0u8; 16];
    left.copy_from_slice(&bytes[112..128]);
    let mut right = [0u8; 16];
    right.copy_from_slice(&bytes[128..144]);
    let status = Status {
        config: packet.config,
        member: packet.member,
        term: packet.term,
        head,
        accepted: None,
        enrollment: None,
        volumes: Some([StoreId(left), StoreId(right)]),
        bands: None,
        body_log: None,
        catalog: None,
    };
    Ok(Response {
        member: packet.member,
        config: packet.config,
        term: packet.term,
        value: Ok(Value::Status(status, word(bytes, 144))),
    })
}

fn design_byte(design: Design) -> u8 {
    match design {
        Design::Complete => 1,
        Design::Detached => 2,
        Design::Participant => 3,
    }
}

fn parse_design(byte: u8) -> Result<Design> {
    match byte {
        1 => Ok(Design::Complete),
        2 => Ok(Design::Detached),
        3 => Ok(Design::Participant),
        _ => Err(Failure::Invalid),
    }
}

fn word(bytes: &[u8], at: usize) -> u64 {
    let mut raw = [0u8; 8];
    raw.copy_from_slice(&bytes[at..at + 8]);
    u64::from_be_bytes(raw)
}

fn nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

fn raw_digest(text: &str) -> Result<[u8; DIGEST_BYTES]> {
    let bytes = text.as_bytes();
    if bytes.len() != DIGEST_HEX {
        return Err(Failure::Invalid);
    }
    let mut raw = [0u8; DIGEST_BYTES];
    for (index, pair) in bytes.as_chunks::<2>().0.iter().enumerate() {
        let high = nibble(pair[0]).ok_or(Failure::Invalid)?;
        let low = nibble(pair[1]).ok_or(Failure::Invalid)?;
        raw[index] = (high << 4) | low;
    }
    Ok(raw)
}

fn text_digest(raw: &[u8]) -> String {
    let mut text = String::with_capacity(DIGEST_HEX);
    for &byte in raw {
        text.push(char::from_digit(u32::from(byte >> 4), 16).expect("nibble"));
        text.push(char::from_digit(u32::from(byte & 0x0f), 16).expect("nibble"));
    }
    text
}
