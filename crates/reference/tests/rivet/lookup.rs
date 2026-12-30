//! Forward and ordinal lookups, correction binding and fenced release.
use super::codec::Id;
use super::format::{
    self, Correction, Endpoint, Entry, PageDesc, Result, Root, Tape, endpoint, halves, make_name,
    need, opposite_half,
};
use super::gate::Gate;
use super::store::{self, Kind, Meter};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Hit {
    pub position: u64,
    pub scope: u8,
    pub name: Id,
    pub tape: Tape,
    pub placed: Option<Endpoint>,
    pub correction: Option<u64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Evidence {
    pub kind: Kind,
    pub link: format::Link,
}

fn record(evidence: &mut Vec<Evidence>, kind: Kind, link: format::Link) {
    if !evidence.iter().any(|item| item.link.file == link.file) {
        evidence.push(Evidence { kind, link });
    }
}

pub fn read_tape(
    cold: &Path,
    root: &Root,
    ordinal: u64,
    m: &mut Meter,
    withheld: Option<&BTreeSet<u32>>,
    evidence: &mut Vec<Evidence>,
) -> Result<Tape> {
    need(ordinal != 0 && ordinal <= root.coverage(), "ordinal range")?;
    let span = format::tape_span(ordinal)?;
    let mut out = [0u8; format::TAPE_BYTES];
    for sector in span.start / format::TAPE_SECTOR..span.end.div_ceil(format::TAPE_SECTOR) {
        let link = *root.tape.get(sector).ok_or("missing-tape")?;
        let data = store::read_blob_at(cold, link, Kind::Tape, m, withheld)?;
        need(data.len() == format::TAPE_SECTOR, "tape width")?;
        record(evidence, Kind::Tape, link);
        let base = sector * format::TAPE_SECTOR;
        let lo = base.max(span.start);
        let hi = (base + format::TAPE_SECTOR).min(span.end);
        out[lo - span.start..hi - span.start].copy_from_slice(&data[lo - base..hi - base]);
    }
    Tape::decode(&out)
}

pub fn read_page(
    cold: &Path,
    root: &Root,
    owner: Endpoint,
    m: &mut Meter,
    withheld: Option<&BTreeSet<u32>>,
    evidence: &mut Vec<Evidence>,
) -> Result<Option<(PageDesc, Vec<Entry>)>> {
    let Some(desc) = root.page(owner) else {
        return Ok(None);
    };
    let raw = store::read_blob_at(cold, desc.link, Kind::Page, m, withheld)?;
    let bytes: &[u8; format::PAGE] = raw.as_slice().try_into().map_err(|_| "page width")?;
    let entries = format::decode_page(bytes, desc.token, desc.count)?;
    need(
        format::page_token(owner, &entries)? == desc.token,
        "page owner",
    )?;
    need(entries.len() == usize::from(desc.count), "page count")?;
    record(evidence, Kind::Page, desc.link);
    Ok(Some((desc, entries)))
}

pub fn read_correction(
    cold: &Path,
    root: &Root,
    sector: u64,
    m: &mut Meter,
    withheld: Option<&BTreeSet<u32>>,
    evidence: &mut Vec<Evidence>,
) -> Result<(Correction, Option<format::Link>)> {
    let Some(desc) = root.correction(sector) else {
        return Ok((Correction::empty(), None));
    };
    let raw = store::read_blob_at(cold, desc.link, Kind::Correction, m, withheld)?;
    let bytes: &[u8; format::CORRECTION_BYTES] =
        raw.as_slice().try_into().map_err(|_| "correction width")?;
    let corr = Correction::decode(bytes)?;
    record(evidence, Kind::Correction, desc.link);
    Ok((corr, Some(desc.link)))
}

struct CorrectionQuery<'a> {
    tape: Tape,
    position: u64,
    name: &'a Id,
}

fn check_correction(
    cold: &Path,
    root: &Root,
    query: CorrectionQuery<'_>,
    m: &mut Meter,
    withheld: Option<&BTreeSet<u32>>,
    evidence: &mut Vec<Evidence>,
) -> Result<Option<u64>> {
    let (sector, slot) = format::correction_address(query.position)?;
    let (corr, _) = read_correction(cold, root, sector, m, withheld, evidence)?;
    if !corr.present(slot) {
        return Ok(None);
    }
    let half = corr.halves[slot];
    let expected = opposite_half(query.name, query.tape.side())?;
    need(half == expected, "correction binding")?;
    Ok(Some(half))
}

pub fn forward_root(
    cold: &Path,
    root: &Root,
    withheld: Option<&BTreeSet<u32>>,
    scope: u8,
    name: &Id,
    m: &mut Meter,
) -> Result<(Option<Hit>, Vec<Evidence>)> {
    let mut evidence = Vec::new();
    let front = root
        .front
        .iter()
        .find(|entry| entry.scope == scope && entry.name == *name);
    let (left, right) = halves(name);
    let endpoints = [
        Endpoint::new(scope, 0, left)?,
        Endpoint::new(scope, 1, right)?,
    ];
    for owner in endpoints {
        let Some((_, entries)) = read_page(cold, root, owner, m, withheld, &mut evidence)? else {
            continue;
        };
        let expected_opposite = if owner.side == 0 { right } else { left };
        let Some(entry) = entries
            .iter()
            .find(|entry| entry.opposite == expected_opposite)
        else {
            continue;
        };
        need(entry.ordinal <= root.coverage(), "entry coverage")?;
        let tape = read_tape(cold, root, entry.ordinal, m, withheld, &mut evidence)?;
        if let Some(f) = front {
            need(
                f.position == entry.ordinal && f.tape == tape,
                "front binding",
            )?;
        }
        need(tape.scope == scope, "tape scope")?;
        let chosen_side = tape.side();
        need(
            tape.chosen == format::half(name, chosen_side)?,
            "tape identity",
        )?;
        let placed_name = if owner.side == 0 {
            make_name(owner.value, expected_opposite)
        } else {
            make_name(expected_opposite, owner.value)
        };
        need(placed_name == *name, "page identity")?;
        let correction = check_correction(
            cold,
            root,
            CorrectionQuery {
                tape,
                position: entry.ordinal,
                name,
            },
            m,
            withheld,
            &mut evidence,
        )?;
        if correction.is_none() {
            let chosen = endpoint(scope, chosen_side, name)?;
            need(owner == chosen, "missing-correction")?;
        }
        return Ok((
            Some(Hit {
                position: entry.ordinal,
                scope,
                name: *name,
                tape,
                placed: Some(owner),
                correction,
            }),
            evidence,
        ));
    }
    need(front.is_none(), "missing front member")?;
    Ok((None, evidence))
}

pub fn ordinal_root(
    cold: &Path,
    root: &Root,
    withheld: Option<&BTreeSet<u32>>,
    ordinal: u64,
    m: &mut Meter,
) -> Result<(Hit, Vec<Evidence>)> {
    need(ordinal != 0 && ordinal <= root.coverage(), "ordinal range")?;
    let mut evidence = Vec::new();
    let tape = read_tape(cold, root, ordinal, m, withheld, &mut evidence)?;
    let (sector, slot) = format::correction_address(ordinal)?;
    let (corr, _) = read_correction(cold, root, sector, m, withheld, &mut evidence)?;
    let (name, placed, correction) = if corr.present(slot) {
        let missing = corr.halves[slot];
        let name = if tape.side() == 0 {
            make_name(tape.chosen, missing)
        } else {
            make_name(missing, tape.chosen)
        };
        need(
            tape.chosen == format::half(&name, tape.side())?,
            "ordinal tape",
        )?;
        (name, None, Some(missing))
    } else {
        let chosen = Endpoint::new(tape.scope, tape.side(), tape.chosen)?;
        let Some((_, entries)) = read_page(cold, root, chosen, m, withheld, &mut evidence)? else {
            return Err("missing-membership");
        };
        let mut found = entries.iter().filter(|entry| entry.ordinal == ordinal);
        let entry = *found.next().ok_or("missing-ordinal")?;
        need(found.next().is_none(), "nonunique-ordinal")?;
        let name = if tape.side() == 0 {
            make_name(tape.chosen, entry.opposite)
        } else {
            make_name(entry.opposite, tape.chosen)
        };
        need(
            tape.chosen == format::half(&name, tape.side())?,
            "ordinal tape",
        )?;
        (name, Some(chosen), None)
    };
    Ok((
        Hit {
            position: ordinal,
            scope: tape.scope,
            name,
            tape,
            placed,
            correction,
        },
        evidence,
    ))
}

pub struct Home {
    cold: PathBuf,
    root: Root,
    expected: [u8; 32],
    policy: u64,
}

impl Home {
    pub fn open(cold: &Path, gate: &Gate, m: &mut Meter) -> Result<Self> {
        let bytes = gate.read_selected(cold, m)?;
        let root = Root::decode(&bytes)?;
        Ok(Self {
            cold: cold.to_path_buf(),
            root,
            expected: gate.selected_digest(),
            policy: gate.policy(),
        })
    }

    pub fn coverage(&self) -> u64 {
        self.root.coverage()
    }

    pub fn through(&self) -> u64 {
        self.root.through
    }

    fn check(&self, gate: &Gate) -> Result<()> {
        need(
            gate.allowed()
                && gate.selected_digest() == self.expected
                && gate.policy() == self.policy,
            "stale-root",
        )?;
        Ok(())
    }

    pub fn resolve_forward(
        &self,
        gate: &Gate,
        scope: u8,
        name: &Id,
        m: &mut Meter,
    ) -> Result<Pending> {
        self.check(gate)?;
        let (hit, evidence) = forward_root(&self.cold, &self.root, None, scope, name, m)?;
        Ok(Pending::new(gate, hit, evidence))
    }

    pub fn resolve_ordinal(&self, gate: &Gate, ordinal: u64, m: &mut Meter) -> Result<Pending> {
        self.check(gate)?;
        let (hit, evidence) = ordinal_root(&self.cold, &self.root, None, ordinal, m)?;
        Ok(Pending::new(gate, Some(hit), evidence))
    }
}

pub struct Pending {
    selected: [u8; 32],
    policy: u64,
    result: Option<Hit>,
    evidence: Vec<Evidence>,
}

impl Pending {
    fn new(gate: &Gate, result: Option<Hit>, evidence: Vec<Evidence>) -> Self {
        Self {
            selected: gate.selected_digest(),
            policy: gate.policy(),
            result,
            evidence,
        }
    }

    pub fn finish(
        self,
        gate: &Gate,
        cold: &Path,
        intent: Option<&str>,
        m: &mut Meter,
    ) -> Result<Option<Hit>> {
        let stale = !gate.allowed()
            || gate.policy() != self.policy
            || gate.selected_digest() != self.selected;
        if stale {
            return Err("stale");
        }
        gate.verify_selected_file(cold, m)
            .map_err(|_| "lost-root")?;
        for evidence in &self.evidence {
            store::read_blob_at(cold, evidence.link, evidence.kind, m, None)
                .map_err(|_| "lost-bytes")?;
        }
        if let (Some(hit), Some(expected)) = (&self.result, intent) {
            need(hit.tape.intent_hex() == expected, "intent")?;
        }
        Ok(self.result)
    }
}
