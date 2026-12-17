//! Parse one independent absence bill and price its terminal interruption.
use super::super::super::pricing::arithmetic::{Res, add, field, mul, rate, require};
use super::prior::Prior;
use super::relay::{self, Relay};
use qoredb_goals::GoalError;
use serde_json::Value;
use std::collections::BTreeMap;

/// Fault class an absence mask describes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Class {
    Single,
    Pair,
    Group,
}

/// One verified absence bill for an ordered target and held group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Case {
    pub target: u64,
    pub held: u64,
    pub mask: u64,
    pub partial_open: u64,
    pub record: u64,
    pub files: u64,
    pub parts: u64,
    pub missing: u64,
    pub target_read: u64,
    pub donor_reads: u64,
    pub donor: u64,
    pub written: u64,
    pub readback: u64,
    pub links: [[u64; 8]; 8],
    pub peak: u64,
}

/// A priced case plus its D040 relay sensitivity.
pub(super) struct Bill {
    pub class: Class,
    pub case: Case,
    pub target_read: u64,
    pub written: u64,
    pub donor: u64,
    pub readback: u64,
    pub sample: u64,
    pub link: u64,
    pub shared: u64,
    pub relay: Relay,
    pub relay_shared: u64,
}

impl Case {
    pub(super) fn class(&self) -> Class {
        match self.mask.count_ones() {
            1 => Class::Single,
            2 => Class::Pair,
            _ => Class::Group,
        }
    }

    fn h(&self) -> Res<u64> {
        add(&[self.target_read, self.written], "case retained group")
    }

    pub(super) fn sample(&self, prior: &Prior) -> Res<u64> {
        let first = add(
            &[self.target_read, self.donor, self.written, self.readback],
            "physical first sweep",
        )?;
        let walk = add(&[prior.route, prior.witness], "route and witness walk")?;
        let overhead = add(
            &[
                mul(2, prior.cold_open, "two cold binds")?,
                mul(2, prior.catalog, "two original catalogs")?,
                mul(2, walk, "two directory walks")?,
                self.partial_open,
            ],
            "terminal interruption bounds",
        )?;
        add(
            &[first, self.h()?, overhead],
            "terminal interruption sample",
        )
    }
}

pub(super) fn price(prior: &Prior, lanes: u64, cases: &[Value]) -> Res<Vec<Bill>> {
    require(
        !cases.is_empty(),
        "at least one independent absence bill is required",
    )?;
    let mut seen: BTreeMap<(u64, u64, u64), Case> = BTreeMap::new();
    let mut bills = Vec::with_capacity(cases.len());
    for value in cases {
        let bill_lanes = field(value.get("lanes"), "bill lane count")?;
        if bill_lanes != lanes {
            continue;
        }
        let case = Case::read(prior, value)?;
        require(
            case.mask < (1 << lanes)
                && (case.mask.count_ones() <= 2 || case.mask == (1 << lanes) - 1),
            "invalid lane mask",
        )?;
        let key = (case.target, case.held, case.mask);
        match seen.get(&key) {
            Some(old) => {
                require(old == &case, "duplicate absence bill changed its charges")?;
                continue;
            }
            None => {
                seen.insert(key, case.clone());
            }
        }
        bills.push(case.bill(prior)?);
    }
    require(
        !bills.is_empty(),
        "no absence bills for the requested lane count",
    )?;
    Ok(bills)
}

impl Case {
    fn read(prior: &Prior, value: &Value) -> Res<Self> {
        require(value.is_object(), "expected one absence bill object")?;
        let target = field(value.get("target"), "target group")?;
        let held = field(value.get("held"), "held group")?;
        let mask = field(value.get("mask"), "absent mask")?;
        require(
            target < 4 && held < 4 && target != held,
            "an ordered target and held group must be two of the four groups",
        )?;
        require(
            mask > 0,
            "an absence mask must name at least one absent device",
        )?;
        require(
            value.get("complete").and_then(Value::as_bool) == Some(true),
            "an absence bill must describe a complete target",
        )?;
        let record = field(value.get("record_bytes"), "record bytes")?;
        let files = field(value.get("checked_files"), "checked files")?;
        let parts = field(value.get("checked_parts"), "checked parts")?;
        let missing = field(value.get("missing_parts"), "missing parts")?;
        require(
            record > 0 && files > 0,
            "a complete bill checks at least one file and record",
        )?;
        require(
            add(&[parts, missing], "checked and missing parts")? > 0,
            "an absence bill names at least one part",
        )?;
        let target_read = field(value.get("target_read_bytes"), "target read bytes")?;
        let donor_reads = field(value.get("donor_reads"), "donor reads")?;
        let donor = field(value.get("donor_bytes"), "donor bytes")?;
        let written = field(value.get("written_bytes"), "written bytes")?;
        let readback = field(value.get("readback_bytes"), "readback bytes")?;
        let h = add(&[target_read, written], "case retained group")?;
        require(
            h == prior.group_bytes,
            "target read and written bytes do not total one group",
        )?;
        require(
            donor == mul(2, written, "two donor reads")?,
            "a 4/2 repair reads two donors for every written byte",
        )?;
        require(
            readback == written,
            "the readback must equal the written group bytes",
        )?;
        if written > 0 {
            require(donor_reads > 0, "a written group needs at least one donor")?;
        }
        let links = links(value.get("links"))?;
        let peak = links.iter().flatten().copied().max().unwrap_or(0);
        Ok(Self {
            target,
            held,
            mask,
            partial_open: field(value.get("partial_open_bytes"), "partial cold reads")?,
            record,
            files,
            parts,
            missing,
            target_read,
            donor_reads,
            donor,
            written,
            readback,
            links,
            peak,
        })
    }

    fn bill(&self, prior: &Prior) -> Res<Bill> {
        let sample = self.sample(prior)?;
        let phase = rate(sample, prior.history, prior.logical, prior.repair_seconds)?;
        let foreground = add(
            &[prior.movement, prior.scan, prior.point, prior.enrollment],
            "lane foreground and enrollment",
        )?;
        let shared = add(
            &[foreground, prior.audit_replay, phase.max(prior.handback)],
            "lane shared rate",
        )?;
        let relay = relay::assess(self, prior, shared)?;
        let relay_shared = add(&[shared, relay.extra], "relayed lane shared rate")?;
        Ok(Bill {
            class: self.class(),
            case: self.clone(),
            target_read: self.target_read,
            written: self.written,
            donor: self.donor,
            readback: self.readback,
            sample,
            link: rate(
                self.peak,
                prior.history,
                prior.logical,
                prior.repair_seconds,
            )?,
            shared,
            relay,
            relay_shared,
        })
    }
}

fn links(value: Option<&Value>) -> Res<[[u64; 8]; 8]> {
    let rows = value
        .and_then(Value::as_array)
        .ok_or_else(|| GoalError::Invalid("missing 8x8 helper link matrix".into()))?;
    require(rows.len() == 8, "a helper link matrix has eight rows")?;
    let mut out = [[0u64; 8]; 8];
    for (i, row) in rows.iter().enumerate() {
        let cells = row
            .as_array()
            .ok_or_else(|| GoalError::Invalid("a helper link row is not an array".into()))?;
        require(cells.len() == 8, "a helper link row has eight columns")?;
        for (j, cell) in cells.iter().enumerate() {
            out[i][j] = cell
                .as_u64()
                .ok_or_else(|| GoalError::Invalid("invalid helper link byte count".into()))?;
        }
    }
    Ok(out)
}
