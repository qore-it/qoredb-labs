//! Compile the frozen Frontier 029 hot clocks from the original Mix 017 State
//! calendars.
//!
//! `frontier-clocks PLAN FRESH` requires the exact frozen
//! `docs/research/frontier-plan.json` bytes, writes one certificate per
//! calendar below `FRESH`, and prints one compact JSON record. Rows price
//! publication timing and pending pressure only: storage, cold traffic and the
//! hardware join belong to the caller.

#[path = "frontier-clocks/calendar.rs"]
mod calendar;
#[path = "frontier-clocks/case.rs"]
mod case;
#[path = "frontier-clocks/price.rs"]
mod price;
#[path = "prefix-audit/reverse.rs"]
mod reverse;
#[path = "frontier-clocks/spec.rs"]
mod spec;
#[cfg(test)]
#[path = "frontier-clocks/tests.rs"]
mod tests;
#[path = "mix-study/trace.rs"]
mod trace;
#[path = "prefix-audit/witness.rs"]
mod witness;

use calendar::Calendar;
use qoredb_goals::canonical::{digest_of, sha256_hex};
use qoredb_goals::envelope;
use serde::Serialize;
use serde_json::{Value, json};
use spec::{BULK_NS, Family, Index, MODES, PROBE_NS, Spec};
use std::{collections::BTreeMap, env, error::Error, fs, path::Path, thread};

const FRONTIER: &[u8] = include_bytes!("../../../../docs/research/frontier-plan.json");
const MIX: &[u8] = include_bytes!("../../../../docs/research/mix-plan.json");
const SCHEMA: &str = "qoredb-frontier/clocks/v1";
const CERT_SCHEMA: &str = "qoredb-frontier/clocks-certificate/v1";
const WORKERS: usize = 8;
const CONTROL_FIT: usize = 48;
pub(crate) type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

pub(crate) struct Header {
    pub frontier_sha256: String,
    pub mix_sha256: String,
}

pub(crate) struct Swept {
    pub rows: Vec<CaseRow>,
    pub file: String,
    pub raw: Vec<u8>,
}

#[derive(Serialize)]
struct Certificate<'a> {
    schema: &'static str,
    frontier_sha256: &'a str,
    mix_sha256: &'a str,
    calendar_sha256: String,
    family: Family,
    position: usize,
    id: usize,
    case: trace::Case,
    work: &'a trace::Work,
    calendar: &'a envelope::Plan,
    rows: &'a [case::Proof],
}

struct CaseRow {
    family: Family,
    id: usize,
    axis: [u8; 3],
    cell: Cell,
    value: Value,
}

#[derive(Clone, Copy, Default)]
struct Cell {
    max: Option<u64>,
    probe: bool,
    greedy: Option<bool>,
    fill: Option<bool>,
    origin_bytes: u64,
}

impl Cell {
    fn step(self) -> i64 {
        self.max.map_or(-1, |ns| ns as i64)
    }
}

pub(crate) fn study(calendar: &Calendar, spec: &Spec, header: &Header) -> Result<Swept> {
    let mut proofs = Vec::with_capacity(MODES.len() * BULK_NS.len() * Index::ALL.len());
    let mut axes = Vec::with_capacity(proofs.capacity());
    for (m, mode) in MODES.iter().enumerate() {
        for (b, bulk_ns) in BULK_NS.iter().enumerate() {
            for (x, index) in Index::ALL.iter().enumerate() {
                axes.push([m as u8, b as u8, x as u8]);
                proofs.push(case::solve(&calendar.plan, spec, mode, *bulk_ns, *index)?);
            }
        }
    }
    let certificate = Certificate {
        schema: CERT_SCHEMA,
        frontier_sha256: &header.frontier_sha256,
        mix_sha256: &header.mix_sha256,
        calendar_sha256: digest_of(&calendar.plan)?,
        family: calendar.family,
        position: calendar.position,
        id: calendar.id,
        case: calendar.case,
        work: &calendar.work,
        calendar: &calendar.plan,
        rows: &proofs,
    };
    let raw = serde_json::to_vec(&certificate)?;
    let digest = sha256_hex(&raw);
    let file = format!("{}/{}.json", calendar.family.name(), calendar.id);
    let mut rows = Vec::with_capacity(proofs.len());
    for (axis, proof) in axes.iter().zip(&proofs) {
        let cell = Cell {
            max: proof.max.as_ref().map(|s| s.step_ns),
            probe: proof.probe.is_some(),
            greedy: proof.greedy.as_ref().map(|r| r.fits),
            fill: proof.fill.as_ref().map(|r| r.fits),
            origin_bytes: proof.origin_bytes,
        };
        let value = json!({
            "family": calendar.family,
            "id": calendar.id,
            "small": calendar.case.small,
            "bulk": calendar.case.bulk,
            "private": calendar.case.private,
            "hot": calendar.case.hot,
            "joint": calendar.case.joint,
            "burst": calendar.case.burst,
            "mode": proof.mode,
            "bulk_ns": proof.bulk_ns,
            "index": proof.index,
            "index_ns": proof.index_ns,
            "origin_bytes": proof.origin_bytes,
            "max_ns": cell.max,
            "probe": cell.probe,
            "greedy": cell.greedy,
            "fill": cell.fill,
            "checks": proof.checks,
            "waves": proof.max.as_ref().map(|s| s.waves.len()),
            "certificate_sha256": digest,
            "proof_sha256": digest_of(proof)?,
        });
        rows.push(CaseRow {
            family: calendar.family,
            id: calendar.id,
            axis: *axis,
            cell,
            value,
        });
    }
    Ok(Swept { rows, file, raw })
}

fn slot(axis: [u8; 3]) -> usize {
    axis[0] as usize * 9 + axis[1] as usize * 3 + axis[2] as usize
}

/// `next` exceeds `previous`, which no allowed price or contract change may cause.
fn grew(previous: i64, next: i64) -> bool {
    next > previous
}

/// Every containment and monotonicity boundary the sweep must satisfy.
fn audit(rows: &[CaseRow], spec: &Spec) -> Result<Value> {
    let mut table: BTreeMap<(u8, usize), [Option<Cell>; 27]> = BTreeMap::new();
    for row in rows {
        let cells = table.entry((row.family.rank(), row.id)).or_default();
        if cells[slot(row.axis)].replace(row.cell).is_some() {
            return Err(format!("duplicate {} {}", row.family.name(), row.id).into());
        }
    }
    let mut screens = [0usize; 3];
    if rows.len() != (48 + 64) * 27 || table.len() != 48 + 64 {
        return Err(format!("{} rows over {} calendars", rows.len(), table.len()).into());
    }
    for ((family, id), slots) in &table {
        if slots.iter().any(Option::is_none) {
            return Err(format!("{family}/{id}: incomplete sweep").into());
        }
        let cell = |m: usize, b: usize, x: usize| slots[m * 9 + b * 3 + x].unwrap_or_default();
        for b in 0..3 {
            for x in 0..3 {
                let pipeline = cell(0, b, x);
                for m in [1, 2] {
                    let other = cell(m, b, x);
                    if grew(pipeline.step(), other.step()) {
                        return Err(format!("{family}/{id}: a mode beat Pipeline").into());
                    }
                    if other.probe && !pipeline.probe {
                        return Err(format!("{family}/{id}: a mode beat the Pipeline probe").into());
                    }
                }
            }
        }
        for m in 0..3 {
            for x in 0..3 {
                if grew(cell(m, 0, x).step(), cell(m, 1, x).step()) {
                    return Err(format!("{family}/{id}: the 28322 price helped").into());
                }
                // The third price drops the 512 B per bulk pending charge, which
                // can turn an overflowing calendar feasible before timing does.
                if grew(cell(m, 1, x).step(), cell(m, 2, x).step())
                    && cell(m, 1, x).origin_bytes <= spec.pending_bytes
                {
                    return Err(format!(
                        "{family}/{id}: the original price helped with room to spare"
                    )
                    .into());
                }
            }
            for b in 0..3 {
                if grew(cell(m, b, 0).step(), cell(m, b, 1).step())
                    || grew(cell(m, b, 1).step(), cell(m, b, 2).step())
                {
                    return Err(format!("{family}/{id}: a richer index helped").into());
                }
            }
        }
        for (m, mode) in MODES.iter().enumerate() {
            for b in 0..3 {
                for x in 0..3 {
                    let cell = cell(m, b, x);
                    if cell.origin_bytes > spec.pending_bytes && cell.max.is_some() {
                        return Err(format!(
                            "{family}/{id}: a schedule survived an overflowing pending charge"
                        )
                        .into());
                    }
                    if cell.max.is_some_and(|ns| ns > spec::FRAME_NS) {
                        return Err(format!("{family}/{id}: step above the frame").into());
                    }
                    if cell.probe != cell.max.is_some_and(|ns| ns >= PROBE_NS) {
                        return Err(
                            format!("{family}/{id}: probe disagrees with the maximum").into()
                        );
                    }
                    if cell.greedy.is_some() != matches!(*mode, "Pipeline" | "Turn") {
                        return Err(format!("{family}/{id}: {mode} Greedy applicability").into());
                    }
                    if cell.fill.is_some() != (*mode == "Pipeline") {
                        return Err(format!("{family}/{id}: {mode} Fill applicability").into());
                    }
                    if cell.origin_bytes > spec.pending_bytes {
                        screens[0] += 1;
                    } else if cell.max.is_none() {
                        screens[1] += 1;
                    } else {
                        screens[2] += 1;
                    }
                }
            }
        }
    }
    Ok(json!({"calendars": table.len(), "rows": rows.len(),
        "screens": {"pending_overflow": screens[0], "no_timing_fit": screens[1], "fit": screens[2]}}))
}

fn control(rows: &[CaseRow]) -> [usize; 4] {
    let mut counts = [0usize; 4];
    for row in rows {
        if row.axis != [0, 0, 0] {
            continue;
        }
        let base = match row.family {
            Family::Primary => 0,
            Family::Transfer => 2,
        };
        counts[base] += usize::from(row.cell.max.is_some());
        counts[base + 1] += usize::from(row.cell.probe);
    }
    counts
}

fn config(spec: &Spec, cfg: &trace::Config) -> Result<()> {
    let mixes: Vec<[usize; 2]> = (0..3)
        .map(|i| [spec.mix_small[i], spec::bulk_offers(spec.mix_small[i])])
        .collect();
    let mix_task = qoredb_goals::TaskKey::new("qoredb.multi-pb", "mixed-service-envelope");
    if cfg.task != mix_task
        || cfg.frame_ns != spec::FRAME_NS
        || cfg.hold_bytes != spec.pending_bytes
        || cfg.probe_ns != spec.probe_ns
        || cfg.first_read_ns != spec::REPLY_NS
        || cfg.timers_ns[2] != spec.probe_ns
        || cfg.mixes != mixes.as_slice()
    {
        return Err("Mix 017 profile is not the frozen calendar generator".into());
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    let [plan, fresh] = args.as_slice() else {
        return Err("usage: frontier-clocks PLAN FRESH".into());
    };
    let bytes = fs::read(plan)?;
    let spec = Spec::load(FRONTIER, &bytes)?;
    let cfg: trace::Config = serde_json::from_slice(MIX)?;
    config(&spec, &cfg)?;
    let calendars = calendar::all(&spec, &cfg)?;
    let header = Header {
        frontier_sha256: sha256_hex(&bytes),
        mix_sha256: sha256_hex(MIX),
    };
    let root = Path::new(fresh);
    if root.exists() {
        return Err(format!("{fresh} already exists: certificates need a fresh directory").into());
    }
    let mut sweeps = thread::scope(|scope| -> Result<Vec<Swept>> {
        let mut workers = vec![];
        for first in 0..WORKERS {
            let (list, spec, header) = (&calendars, &spec, &header);
            workers.push(scope.spawn(move || -> Result<Vec<Swept>> {
                let mut out = vec![];
                for index in (first..list.len()).step_by(WORKERS) {
                    out.push(study(&list[index], spec, header)?);
                }
                Ok(out)
            }));
        }
        let mut sweeps = vec![];
        for worker in workers {
            sweeps.extend(worker.join().map_err(|_| "clock worker panicked")??);
        }
        Ok(sweeps)
    })?;
    let mut rows: Vec<CaseRow> = Vec::with_capacity(calendars.len() * 27);
    for swept in &mut sweeps {
        rows.append(&mut swept.rows);
    }
    rows.sort_by_key(|row| (row.family.rank(), row.id, row.axis));
    let counts = audit(&rows, &spec)?;
    let control = control(&rows);
    if control[0] != CONTROL_FIT {
        return Err(format!(
            "control lost: {} of 48 primary calendars fit 13172/None Pipeline",
            control[0]
        )
        .into());
    }
    // Certificates appear only after every row and boundary has been checked.
    fs::create_dir(root)?;
    for family in Family::ALL {
        fs::create_dir(root.join(family.name()))?;
    }
    for swept in &sweeps {
        fs::write(root.join(&swept.file), &swept.raw)?;
    }
    let rows: Vec<Value> = rows.into_iter().map(|row| row.value).collect();
    println!(
        "{}",
        serde_json::to_string(&json!({
            "schema": SCHEMA,
            "plan_sha256": header.frontier_sha256,
            "mix_sha256": header.mix_sha256,
            "qualification_evidence": false,
            "probe_ns": PROBE_NS,
            "width": spec.width,
            "reserve_pct": spec.reserve_pct,
            "frame_ns": spec::FRAME_NS,
            "pending_cap_bytes": spec.pending_bytes,
            "reply_ns": spec::REPLY_NS,
            "turn_ns": spec::TURN_NS,
            "mixed_stride": spec::MIXED_STRIDE,
            "bulk_ns": BULK_NS,
            "indexes": Index::ALL,
            "numerators": Index::ALL.iter().map(|index| spec.numerator(*index)).collect::<Vec<_>>(),
            "modes": MODES,
            "counts": counts,
            "control": {"mode": MODES[0], "bulk_ns": BULK_NS[0], "index": Index::None,
                "primary": {"fit": control[0], "probe": control[1], "total": 48},
                "transfer": {"fit": control[2], "probe": control[3], "total": 64}},
            "rows": rows,
        }))?
    );
    Ok(())
}
