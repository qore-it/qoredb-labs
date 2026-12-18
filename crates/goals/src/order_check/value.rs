//! Independent check of the scalar decisions, compact records, page traffic and verification debt.
use super::*;
use history::waves::series::{Series, series};
use mount::price::generation::{self, Physical};
use order::{
    value::{self as data, Arm, Layout},
    wave::{SHAPES, Shape},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    os::unix::fs::MetadataExt,
};

mod access;
mod encoding;
mod scan;
#[cfg(test)]
mod tests;

const PAGE: usize = 4096;
const CLOCK: u64 = 600_000_000_000;
type Inventory = BTreeSet<(u64, u64)>;

fn directory(dir: &Path, n: usize) -> Result<()> {
    require(
        dir.symlink_metadata()?.is_dir() && fs::read_dir(dir)?.count() == n,
        "wrong directory or inventory",
    )
}

fn file_bytes(dir: &Path, name: &str, expected: &[u8], seen: &mut Inventory) -> Result<()> {
    let path = dir.join(name);
    let info = path.symlink_metadata()?;
    require(
        info.nlink() == 1 && seen.insert((info.dev(), info.ino())),
        "aliased value file",
    )?;
    require(
        pinned(&path, &sha256_hex(expected), 8 << 20)? == expected,
        "different cold bytes",
    )
}

fn source(dir: &Path, s: &data::Source, shape: Shape, seen: &mut Inventory) -> Result<Series> {
    let scalar = series(s.domain, shape)?;
    require(s.head == scalar.head, "different linked tip")?;
    require(
        s.feeds == scalar.feeds,
        "different delivery or version links",
    )?;
    require(
        s.points_sha256 == scalar.points_sha256,
        "wrong temporal selection",
    )?;
    require(
        s.retries_sha256 == scalar.retries_sha256,
        "wrong reopened retries",
    )?;
    require(
        s.source_sha256 == scalar.source_sha256,
        "wrong transcript or application pins",
    )?;
    require(
        (1..=CLOCK).contains(&s.elapsed_ns) && (1..=CLOCK).contains(&s.reopen_ns),
        "invalid history timing",
    )?;
    file_bytes(dir, "source.json", &serde_json::to_vec(&scalar.rows)?, seen)?;
    Ok(scalar)
}

fn replace(dir: &Path, b: &data::Replacement, pack: &[u8], seen: &mut Inventory) -> Result<()> {
    let mut changed = pack.to_vec();
    changed[0] ^= 1;
    let extra = if b.cloned { 0 } else { pack.len() };
    require(
        b.damaged_sha256 == sha256_hex(&changed)
            && b.repaired_sha256 == sha256_hex(pack)
            && b.written == (PAGE + extra) as u64
            && b.checked == pack.len() as u64
            && (1..=CLOCK).contains(&b.elapsed_ns),
        "incorrect repair or recheck bill",
    )?;
    file_bytes(dir, "damaged", &changed, seen)?;
    file_bytes(dir, "repaired", pack, seen)
}

fn check_arm(
    dir: &Path,
    shape: Shape,
    domain: [u8; 16],
    history: &Series,
    arm: &Arm,
    seen: &mut Inventory,
) -> Result<(Value, Physical)> {
    let k = arm.k;
    let count = data::COHORTS / arm.cohorts;
    let positions = history.rows.len() / count;
    let dir = dir.join(format!("{:?}-{}-{k}", arm.layout, arm.cohorts));
    directory(&dir, count + 2)?;
    require(
        arm.cases.len() == count && (1..=CLOCK).contains(&arm.build_ns),
        "missing generations or build interval",
    )?;
    let mut latest = BTreeMap::new();
    let mut totals = access::Totals::default();
    let mut start_doc = 0;
    for (i, (rows, c)) in history.rows.chunks(positions).zip(&arm.cases).enumerate() {
        let b = encoding::encode(
            domain,
            data::EPOCH,
            arm.layout,
            k,
            i * positions,
            rows,
            &mut latest,
        )?;
        let sub = dir.join(i.to_string());
        directory(&sub, k + 5)?;
        require(
            sha256_hex(&b.root) == c.root_sha256,
            "unexpected generation seal",
        )?;
        let digest = sha256_hex(&serde_json::to_vec(rows)?);
        require(
            c.rows_sha256 == digest && c.restored_sha256 == digest,
            "reopened series differs",
        )?;
        for copy in 0..3 {
            file_bytes(&sub, &format!("{copy}.root"), &b.root, seen)?;
        }
        for (role, p) in b.packs.iter().enumerate() {
            file_bytes(&sub, &format!("{role}.pack"), p, seen)?;
        }
        if i == 0 {
            replace(&dir, &arm.replacement, &b.packs[0], seen)?;
        }
        let end = start_doc + b.committed.iter().map(|v| v.2).sum::<usize>();
        let docs = history
            .documents
            .get(start_doc..end)
            .ok_or_else(|| bad("not enough committed documents"))?;
        totals.record(arm.layout, c, &b, docs)?;
        start_doc = end;
    }
    require(
        start_doc == history.documents.len(),
        "unobserved committed outputs",
    )?;
    totals.finish(shape, arm)
}

fn audit(root: &Path, r: &data::Report, baseline: &Value) -> Result<Value> {
    let mut domains = BTreeSet::new();
    let mut seen = Inventory::new();
    let mut summaries = vec![];
    let mut layouts = vec![];
    let mut cases = vec![];
    require(
        r.histories.len() == SHAPES.len(),
        "missing continuing histories",
    )?;
    for (&shape, h) in SHAPES.iter().zip(&r.histories) {
        require(
            h.shape == shape && domains.insert(h.source.domain),
            "wrong profile or repeated domain",
        )?;
        let dir = root.join(format!("{shape:?}"));
        let arms = data::WIDTHS.len() * 2 * data::LAYOUTS.len();
        directory(&dir, arms + 2)?;
        let s = source(&dir, &h.source, shape, &mut seen)
            .map_err(|e| bad(&format!("{shape:?}: {e}")))?;
        require(h.layouts.len() == arms, "missing value arms")?;
        summaries.push(
            json!({"shape":shape,"decisions":s.rows.len(),"feeds":s.feeds.len(),
            "versions":s.documents.len(),"payload_bytes":s.documents.len()*472,"head":s.head,
            "history_ns":h.source.elapsed_ns,"reopen_ns":h.source.reopen_ns}),
        );
        let mut iter = h.layouts.iter();
        for width in data::WIDTHS {
            for k in [2, 3] {
                for layout in data::LAYOUTS {
                    let arm = iter.next().ok_or_else(|| bad("missing layout"))?;
                    require(
                        (arm.layout, arm.cohorts, arm.k) == (layout, width, k),
                        "changed generation schedule",
                    )?;
                    let (row, physical) =
                        check_arm(&dir, shape, h.source.domain, &s, arm, &mut seen)
                            .map_err(|e| bad(&format!("{shape:?}/{layout:?}/{width}/{k}: {e}")))?;
                    layouts.push(row);
                    cases.push(physical);
                }
            }
        }
    }
    let price = generation::compare(&cases, baseline)?;
    Ok(
        json!({"schema":"qoredb-goals/verify-value/v1","verified":true,"qualification":"none",
            "histories":summaries,"files":seen.len(),"layouts":layouts,"capacity":price,"mount_sha256":r.mount_sha256,
            "limitations":["Closed generated histories only. No live cold authority or cross-domain state sharing.",
                "Full materialization during acquisition, exact-version reads after routing. File-page requests, not hardware measurements.",
                "A verified holder page can pay once for its current physical pass. Missing pages remain due; no logical audit waiver.",
                "The repair changes a disposable copy, not the serving generation. Reflink support and elapsed times are observations."]
        }),
    )
}

pub(super) fn verified(
    cli: &Cli,
    root: &Path,
    r: &data::Report,
    pin: &str,
    bin: &str,
) -> Result<(Value, Value)> {
    require(
        r.schema == data::SCHEMA && r.profile == order::PROFILE && r.qualification == "none",
        "invalid value study",
    )?;
    pinned(Path::new(required(cli, bin)?), &r.binary_sha256, 256 << 20)?;
    let prior = Path::new(required(cli, "mount")?);
    require(prior.symlink_metadata()?.is_dir(), "not a mount trial")?;
    let source = pinned(&prior.join("report.json"), &r.mount_sha256, 4 << 20)?;
    let baseline = mount::verified(cli, prior, &source, "mount-bin")?;
    let mut out = audit(root, r, &baseline)?;
    out["scans"] = scan::verify(cli, root, r, pin)?;
    out["report_sha256"] = json!(pin);
    Ok((out, baseline))
}

pub(super) fn run(cli: &Cli, root: &Path, raw: &[u8], pin: &str) -> Result<ExitCode> {
    let r: data::Report = serde_json::from_slice(raw)?;
    let (out, _) = verified(cli, root, &r, pin, "bin")?;
    if cli.json {
        print_json(&out)?;
    } else {
        println!(
            "Verified {} continuing histories · {pin}",
            r.histories.len()
        );
    }
    Ok(ExitCode::SUCCESS)
}
