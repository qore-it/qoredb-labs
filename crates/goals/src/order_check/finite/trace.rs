//! Bind each selected wave trace to its named hops and framed member charges.
use super::expect::{self, CalledHop};
use super::*;
use qoredb_goals::convergence::finite::evidence::Hop;

struct Packet {
    member: usize,
    call: Value,
    reply: Value,
    start: u64,
    end: u64,
    request: u64,
    response: u64,
}

fn add(a: u64, b: u64) -> Result<u64> {
    a.checked_add(b).ok_or_else(|| bad("byte charge overflow"))
}

fn parse(exchange: &Exchange, config: &Value) -> Result<Packet> {
    let request: Value = serde_json::from_str(&exchange.request)?;
    let member = usize::try_from(number(&request, "member")?).map_err(|_| bad("invalid member"))?;
    let call = &request["call"];
    require(
        member < 3
            && request == json!({"config":config,"member":member,"term":2,"call":call})
            && serde_json::to_vec(&request)?.len() == exchange.request.len(),
        "invalid packet envelope",
    )?;
    let request_bytes = add(exchange.request.len() as u64, 4)?;
    let (reply, response_bytes) = match (&exchange.response, member) {
        (None, 2)
            if call == "Inspect"
                || ["Ballot", "Precheck", "Recheck", "Offer", "StageWaves"]
                    .iter()
                    .any(|name| call.get(*name).is_some()) =>
        {
            (Value::Null, 0)
        }
        (Some(raw), 0 | 1) => {
            let reply: Value = serde_json::from_str(raw)?;
            let value = &reply["value"]["Ok"];
            require(
                !value.is_null()
                    && reply
                        == json!({"member":member,"config":config,"term":2,"value":{"Ok":value}})
                    && serde_json::to_vec(&reply)?.len() == raw.len(),
                "invalid peer response",
            )?;
            (value.clone(), add(raw.len() as u64, 4)?)
        }
        _ => return Err(bad("missing voter or response from withheld member")),
    };
    Ok(Packet {
        member,
        call: call.clone(),
        reply,
        start: exchange.start_ns,
        end: exchange.finish_ns,
        request: request_bytes,
        response: response_bytes,
    })
}

struct Reader<'a> {
    packets: &'a [Packet],
    at: usize,
    after: u64,
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize, deadline: u64) -> Result<&'a [Packet]> {
        let end = self
            .at
            .checked_add(count)
            .filter(|end| *end <= self.packets.len())
            .ok_or_else(|| bad("incomplete wave round"))?;
        let packets = self.packets;
        let items = &packets[self.at..end];
        self.at = end;
        require(
            items.iter().all(|packet| packet.start >= self.after),
            "duplicate voter, overlap or missing round",
        )?;
        let mut after = self.after;
        for packet in items {
            after = after.max(packet.end);
        }
        require(after <= deadline, "response after phase boundary")?;
        self.after = after;
        Ok(items)
    }
}

fn read_hop(reader: &mut Reader<'_>, expected: &CalledHop, deadline: u64) -> Result<Hop> {
    let answer = expected
        .answer
        .as_ref()
        .ok_or_else(|| bad("missing read answer"))?;
    let inspect = reader.take(3, deadline)?;
    let mut seen = [false; 3];
    let (mut local_req, mut local_reply, mut request, mut response, mut withheld) =
        (0u64, 0u64, 0u64, 0u64, 0u64);
    for packet in inspect {
        require(
            packet.member < 3 && !seen[packet.member],
            "duplicate or unknown voter in read barrier",
        )?;
        seen[packet.member] = true;
        require(
            packet.call.as_str() == Some("Inspect"),
            "missing read barrier",
        )?;
        match packet.member {
            0 => {
                require(packet.response > 0, "missing surviving response")?;
                local_req = packet.request;
                local_reply = packet.response;
            }
            1 => {
                require(packet.response > 0, "missing surviving response")?;
                request = packet.request;
                response = packet.response;
            }
            2 => {
                require(
                    packet.response == 0 && packet.reply.is_null(),
                    "withheld member replied",
                )?;
                withheld = packet.request;
            }
            _ => return Err(bad("invalid voter")),
        }
    }
    require(
        seen == [true, true, true]
            && local_req > 0
            && local_reply > 0
            && request > 0
            && response > 0
            && withheld > 0,
        "incomplete read barrier or withheld member",
    )?;
    let data_slice = reader.take(1, deadline)?;
    let data = &data_slice[0];
    require(
        data.member == 0
            && data.response > 0
            && data.call == expected.call
            && &data.reply == answer,
        "local read, late input or feed changed",
    )?;
    let local = add(
        add(add(local_req, local_reply)?, data.request)?,
        data.response,
    )?;
    Ok(Hop {
        kind: expected.kind.to_owned(),
        request,
        response,
        withheld,
        local,
    })
}

fn round_hop(
    reader: &mut Reader<'_>,
    expected: &CalledHop,
    deadline: u64,
    withhold: bool,
) -> Result<Hop> {
    let slice = reader.take(if withhold { 3 } else { 2 }, deadline)?;
    let mut seen = [false; 3];
    let (mut local, mut request, mut response, mut withheld) = (0u64, 0u64, 0u64, 0u64);
    for packet in slice {
        require(
            packet.member < 3 && !seen[packet.member],
            "duplicate or unknown voter",
        )?;
        seen[packet.member] = true;
        require(packet.call == expected.call, "wrong call kind")?;
        match packet.member {
            0 => {
                require(packet.response > 0, "missing surviving response")?;
                local = add(packet.request, packet.response)?;
            }
            1 => {
                require(packet.response > 0, "missing surviving response")?;
                request = packet.request;
                response = packet.response;
            }
            2 => {
                require(
                    withhold && packet.response == 0 && packet.reply.is_null(),
                    "unexpected withheld member or response",
                )?;
                withheld = packet.request;
            }
            _ => return Err(bad("invalid voter")),
        }
    }
    if withhold {
        require(
            seen == [true, true, true] && withheld > 0,
            "incomplete quorum or withheld member",
        )?;
    } else {
        require(seen == [true, true, false], "unexpected withheld member")?;
        withheld = 0;
    }
    require(
        local > 0 && request > 0 && response > 0,
        "incomplete surviving quorum",
    )?;
    Ok(Hop {
        kind: expected.kind.to_owned(),
        request,
        response,
        withheld,
        local,
    })
}

pub(super) fn hops(
    trace: &[Exchange],
    sample: &order::wave::Sample,
    expected: &history::waves::Expected,
    shape: order::wave::Shape,
    config: &Value,
) -> Result<Vec<Vec<Hop>>> {
    let mut packets = Vec::with_capacity(trace.len());
    let mut last = sample.start_ns;
    for exchange in trace {
        let packet = parse(exchange, config)?;
        require(
            last <= packet.start && packet.start <= packet.end && packet.end <= sample.drained_ns,
            "unordered or unbounded exchange",
        )?;
        last = packet.start;
        packets.push(packet);
    }
    let mut reader = Reader {
        packets: &packets,
        at: 0,
        after: sample.start_ns,
    };
    let mut result = Vec::with_capacity(sample.steps.len());
    for (ordinal, step) in sample.steps.iter().enumerate() {
        let mut hops = Vec::new();
        for call in expect::pre_calls(shape, expected, ordinal)? {
            hops.push(read_hop(&mut reader, &call, step.inputs_ns)?);
        }
        reader.after = step.inputs_ns;
        let post = expect::post_calls(expected, ordinal)?;
        require(post.len() == 5, "missing control hops")?;
        let offer = post.first().ok_or_else(|| bad("missing offer hop"))?;
        hops.push(round_hop(&mut reader, offer, step.launched_ns, true)?);
        reader.after = step.release_ns;
        let publish = post.get(1).ok_or_else(|| bad("missing publish hop"))?;
        hops.push(round_hop(&mut reader, publish, step.ack_ns, false)?);
        let learn = post.get(2).ok_or_else(|| bad("missing learn hop"))?;
        hops.push(round_hop(&mut reader, learn, step.ack_ns, false)?);
        reader.after = step.ack_ns;
        let view = post.get(3).ok_or_else(|| bad("missing view hop"))?;
        hops.push(read_hop(&mut reader, view, step.read_ns)?);
        let follow = post.get(4).ok_or_else(|| bad("missing follow hop"))?;
        hops.push(read_hop(&mut reader, follow, step.read_ns)?);
        reader.after = step.end_ns;
        result.push(hops);
    }
    require(reader.at == packets.len(), "unaccounted exchanges")?;
    let mut packet_total = 0u64;
    for packet in &packets {
        packet_total = add(packet_total, add(packet.request, packet.response)?)?;
    }
    let mut hop_total = 0u64;
    for hop in result.iter().flatten() {
        let fields = add(
            add(hop.request, hop.response)?,
            add(hop.withheld, hop.local)?,
        )?;
        hop_total = add(hop_total, fields)?;
    }
    require(packet_total == hop_total, "unaccounted framed packets")?;
    Ok(result)
}
