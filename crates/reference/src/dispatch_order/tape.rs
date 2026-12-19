//! Optimistic zero-service replay of the live voter fan-outs.
mod owner;
use crate::{Result, ns};
pub(crate) use owner::compare;
pub(super) use owner::polled;
use qoredb::quorum::{Network, Packet, Response};
use qoredb_goals::canonical::digest_of;
use qoredb_goals::order::Exchange;
use qoredb_goals::order::dispatch::{Arm, Probe, Span};
use qoredb_reference::checked;
use serde_json::Value;
use std::{sync::Mutex, thread, time::Instant};

struct Round {
    members: Vec<u8>,
    packets: Vec<Packet>,
    requests: Vec<String>,
    responses: Vec<Option<String>>,
    typed: Vec<Option<Response>>,
}

#[derive(Default)]
struct Slot {
    expected: bool,
    calls: u64,
    jobs: Option<[u64; 2]>,
    response: Option<Response>,
}

struct Wire {
    clock: Instant,
    slots: [Mutex<Slot>; 3],
    invalid: Mutex<u64>,
}

impl Wire {
    fn new(clock: Instant) -> Self {
        Self {
            clock,
            slots: std::array::from_fn(|_| Mutex::new(Slot::default())),
            invalid: Mutex::new(0),
        }
    }

    fn install(&self, round: &mut Round) -> Result<()> {
        for slot in &self.slots {
            let mut slot = slot.lock().map_err(|_| "replay transport lock")?;
            if slot.response.is_some() {
                return Err("stale replay response".into());
            }
            slot.expected = false;
            slot.calls = 0;
            slot.jobs = None;
        }
        for (index, &member) in round.members.iter().enumerate() {
            let slot = self
                .slots
                .get(usize::from(member))
                .ok_or("invalid replay member")?;
            let mut slot = slot.lock().map_err(|_| "replay transport lock")?;
            if slot.expected {
                return Err("duplicate replay member".into());
            }
            slot.expected = true;
            slot.response = round.typed[index].take();
        }
        Ok(())
    }

    fn deliver(&self, member: u8, _packet: &Packet) -> Option<Response> {
        let entry = ns(self.clock);
        let Some(slot) = self.slots.get(usize::from(member)) else {
            let mut invalid = self.invalid.lock().expect("replay transport");
            *invalid += 1;
            return None;
        };
        let mut slot = slot.lock().expect("replay transport");
        let response = slot.response.take();
        slot.calls += 1;
        let exit = ns(self.clock);
        if slot.calls == 1 {
            slot.jobs = Some([entry, exit]);
        }
        response
    }

    fn take_jobs(&self, members: &[u8], begin: u64, end: u64) -> Result<Vec<[u64; 2]>> {
        let mut jobs = Vec::with_capacity(members.len());
        for (index, &member) in members.iter().enumerate() {
            let slot = self.slots[usize::from(member)]
                .lock()
                .map_err(|_| "replay transport lock")?;
            if !slot.expected || slot.calls == 0 {
                return Err(format!("lost replay send for member {member}"));
            }
            if slot.calls > 1 {
                return Err(format!("extra replay send for member {member}"));
            }
            let job = slot
                .jobs
                .ok_or_else(|| format!("missing replay job {index}"))?;
            if !(begin <= job[0] && job[0] < job[1] && job[1] <= end) {
                return Err(format!("replay job {index} outside span"));
            }
            jobs.push(job);
        }
        for (member, slot) in self.slots.iter().enumerate() {
            let slot = slot.lock().map_err(|_| "replay transport lock")?;
            let present = members.iter().any(|&value| usize::from(value) == member);
            if !present && (slot.expected || slot.calls != 0) {
                return Err(format!("extra replay send for member {member}"));
            }
        }
        if *self.invalid.lock().map_err(|_| "replay transport lock")? != 0 {
            return Err("extra replay send for unknown member".into());
        }
        Ok(jobs)
    }
}

impl Network for Wire {
    fn send(&self, member: u8, packet: &Packet) -> Option<Response> {
        self.deliver(member, packet)
    }
}

struct Decoded {
    member: u8,
    packet: Packet,
    request: String,
    response: Option<String>,
    typed: Option<Response>,
}

fn packet_member(request: &str) -> Result<u8> {
    let value: Value = serde_json::from_str(request).map_err(|e| format!("packet JSON: {e}"))?;
    let member = value
        .get("member")
        .and_then(Value::as_u64)
        .ok_or("missing packet member")?;
    let member = u8::try_from(member).map_err(|_| "invalid packet member")?;
    if member >= 3 {
        return Err(format!("invalid packet member {member}"));
    }
    Ok(member)
}

fn decode(exchange: &Exchange) -> Result<Decoded> {
    let request = exchange.request.clone();
    let member = packet_member(&request)?;
    let packet: Packet =
        serde_json::from_str(&request).map_err(|e| format!("packet decode: {e}"))?;
    if serde_json::to_string(&packet).map_err(|e| format!("packet encode: {e}"))? != request {
        return Err("typed packet did not roundtrip".into());
    }
    let response = exchange.response.clone();
    let typed = match &response {
        None if member == 2 => None,
        None => return Err("missing active replay reply".into()),
        Some(raw) => {
            if member == 2 {
                return Err("withheld member 2 returned a response".into());
            }
            let value: Response =
                serde_json::from_str(raw).map_err(|e| format!("response decode: {e}"))?;
            if serde_json::to_string(&value).map_err(|e| format!("response encode: {e}"))? != *raw {
                return Err("typed response did not roundtrip".into());
            }
            let json: Value =
                serde_json::from_str(raw).map_err(|e| format!("response JSON: {e}"))?;
            let returned = json
                .get("member")
                .and_then(Value::as_u64)
                .ok_or("missing response member")?;
            if returned != u64::from(member) {
                return Err(format!(
                    "response member {returned} does not match request member {member}"
                ));
            }
            Some(value)
        }
    };
    Ok(Decoded {
        member,
        packet,
        request,
        response,
        typed,
    })
}

fn prepare(calls: &[Exchange], spans: &[Span]) -> Result<Vec<Round>> {
    let mut order: Vec<usize> = (0..calls.len()).collect();
    order.sort_by_key(|&index| (calls[index].start_ns, index));
    let mut position = vec![0usize; calls.len()];
    for (at, &index) in order.iter().enumerate() {
        position[index] = at;
    }
    let mut used = vec![false; calls.len()];
    let mut rounds = Vec::with_capacity(spans.len());
    for span in spans {
        if span.begin > span.end {
            return Err("live span ends before it begins".into());
        }
        if !(2..=3).contains(&span.count) {
            return Err(format!(
                "live span covers {} exchanges, not 2 or 3",
                span.count
            ));
        }
        let matched: Vec<usize> = order
            .iter()
            .copied()
            .filter(|&index| {
                let exchange = &calls[index];
                exchange.start_ns >= span.begin && exchange.finish_ns <= span.end
            })
            .collect();
        if matched.len() != span.count {
            return Err(format!(
                "live span covers {} exchanges, expected {}",
                matched.len(),
                span.count
            ));
        }
        let first = matched
            .iter()
            .map(|&i| position[i])
            .min()
            .ok_or("empty live span")?;
        let last = matched
            .iter()
            .map(|&i| position[i])
            .max()
            .ok_or("empty live span")?;
        if last - first + 1 != matched.len() {
            return Err("live span exchanges are not adjacent".into());
        }
        for &index in &matched {
            if std::mem::replace(&mut used[index], true) {
                return Err("exchange covered by more than one live span".into());
            }
        }
        let mut decoded = matched
            .iter()
            .map(|&index| decode(&calls[index]))
            .collect::<Result<Vec<_>>>()?;
        decoded.sort_by_key(|item| item.member);
        let members: Vec<u8> = decoded.iter().map(|item| item.member).collect();
        if members != (0..decoded.len() as u8).collect::<Vec<_>>() {
            return Err("live fanout members are not ascending from zero".into());
        }
        let mut packets = Vec::with_capacity(decoded.len());
        let mut requests = Vec::with_capacity(decoded.len());
        let mut responses = Vec::with_capacity(decoded.len());
        let mut typed = Vec::with_capacity(decoded.len());
        for item in decoded {
            packets.push(item.packet);
            requests.push(item.request);
            responses.push(item.response);
            typed.push(item.typed);
        }
        rounds.push(Round {
            members,
            packets,
            requests,
            responses,
            typed,
        });
    }
    Ok(rounds)
}

fn run_rounds<S: Network>(
    clock: Instant,
    sender: &S,
    wire: &Wire,
    rounds: Vec<Round>,
) -> Result<Vec<Probe>> {
    let mut probes = Vec::with_capacity(rounds.len());
    for mut round in rounds {
        wire.install(&mut round)?;
        let packets = std::mem::take(&mut round.packets);
        let cpu_before = super::cpu();
        let begin = ns(clock);
        let outcome = Network::scatter(sender, packets);
        let end = ns(clock);
        let cpu_after = super::cpu();
        let result = checked(outcome)?;
        if end <= begin {
            return Err("replay span ends before it begins".into());
        }
        let cpu_ns = cpu_after
            .checked_sub(cpu_before)
            .filter(|elapsed| *elapsed > 0)
            .ok_or("nonpositive process CPU sample")?;
        if result.len() != round.members.len() {
            return Err(format!(
                "replay returned {} results for {} members",
                result.len(),
                round.members.len()
            ));
        }
        let jobs = wire.take_jobs(&round.members, begin, end)?;
        let frames_sha256 = verify_frames(&round, &result)?;
        probes.push(Probe {
            span: Span {
                begin,
                end,
                count: jobs.len(),
            },
            jobs,
            frames_sha256,
            cpu_ns,
        });
    }
    Ok(probes)
}

fn verify_frames(round: &Round, result: &[Option<Response>]) -> Result<String> {
    if result.len() != round.members.len() {
        return Err("wrong response count".into());
    }
    let mut frames = Vec::with_capacity(result.len());
    for (index, &member) in round.members.iter().enumerate() {
        let returned = result[index]
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| e.to_string())?;
        if returned != round.responses[index] {
            return Err(format!("changed replay response for member {member}"));
        }
        frames.push((member, &round.requests[index], returned));
    }
    digest_of(&frames).map_err(|e| e.to_string())
}

pub(super) fn replay(
    clock: Instant,
    arm: Arm,
    calls: &[Exchange],
    rounds: &[Span],
) -> crate::Result<(u64, u64, u64, Vec<Probe>)> {
    let start = ns(clock);
    let prepared = prepare(calls, rounds)?;
    let wire = Wire::new(clock);
    match arm {
        Arm::Scoped => {
            let ready = ns(clock);
            let probes = run_rounds(clock, &wire, &wire, prepared)?;
            let end = ns(clock);
            Ok((start, ready, end, probes))
        }
        Arm::Resident => {
            let mut ready = 0;
            let mut probes = Vec::new();
            thread::scope(|scope| -> Result<()> {
                let resident = checked(qoredb::quorum::Resident::new(scope, &wire))?;
                ready = ns(clock);
                probes = run_rounds(clock, &resident, &wire, prepared)?;
                Ok(())
            })?;
            let end = ns(clock);
            Ok((start, ready, end, probes))
        }
        Arm::Owner => {
            let (ready, probes) = thread::scope(|scope| -> Result<_> {
                let owner = polled(scope, &wire)?;
                Ok((ns(clock), run_rounds(clock, &owner, &wire, prepared)?))
            })?;
            Ok((start, ready, ns(clock), probes))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isolated_slots_require_one_exact_delivery() {
        let wire = Wire::new(Instant::now());
        let mut round = Round {
            members: vec![0, 1],
            packets: vec![],
            requests: vec![],
            responses: vec![],
            typed: vec![None, None],
        };
        wire.install(&mut round).unwrap();
        assert!(wire.take_jobs(&round.members, 0, u64::MAX).is_err());
        let slot = &wire.slots[0];
        slot.lock().unwrap().calls = 2;
        assert!(
            wire.take_jobs(&round.members, 0, u64::MAX)
                .unwrap_err()
                .contains("extra")
        );
        for member in [0, 1] {
            let mut s = wire.slots[member].lock().unwrap();
            s.calls = 1;
            s.jobs = Some([11, 12]);
        }
        assert_eq!(
            wire.take_jobs(&round.members, 10, 12).unwrap(),
            [[11, 12]; 2]
        );
        assert!(wire.take_jobs(&round.members, 10, 11).is_err());
        wire.slots[2].lock().unwrap().calls = 1;
        assert!(wire.take_jobs(&round.members, 10, 12).is_err());
    }

    #[test]
    fn reject_absent_or_ambiguous_live_fanout() {
        let span = Span {
            begin: 1,
            end: 4,
            count: 2,
        };
        assert!(prepare(&[], &[span]).is_err());
        assert!(packet_member(r#"{"member":3}"#).is_err());
        assert!(packet_member(r#"{"member":256}"#).is_err());
        assert!(packet_member(r#"{"call":"Inspect"}"#).is_err());
        assert!(prepare(&[], &[Span { count: 1, ..span }]).is_err());
    }
}
