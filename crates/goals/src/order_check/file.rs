//! Check the source history, both physical records and all modeled coverage gaps.
use super::*;
use order::{
    file::{self as data, Facts, Loss},
    wave::{self, SHAPES, Shape},
};
use std::{collections::BTreeSet, os::unix::fs::MetadataExt};

pub(super) mod oracle;
pub(super) mod prices;
#[cfg(test)]
mod tests;
const PAGE: usize = 4096;

pub(super) fn physical(
    root: &Path,
    name: &str,
    pin: &str,
    expected: &[u8],
    files: &mut BTreeSet<(u64, u64)>,
) -> Result<()> {
    let path = root.join(name);
    let info = path.symlink_metadata()?;
    require(
        info.nlink() == 1 && files.insert((info.dev(), info.ino())),
        "aliased measurement file",
    )?;
    require(
        pinned(&path, pin, 3 * 8 * PAGE as u64)? == expected,
        "unexpected indexed outcome bytes",
    )
}

fn audit_gaps(
    root: &Path,
    r: &data::Report,
    images: &[oracle::Expected],
    files: &mut BTreeSet<(u64, u64)>,
) -> Result<Value> {
    let mut count = 0;
    let mut restored = 0;
    let mut transferred = 0;
    let mut by_kind = vec![];
    for (shape, image) in SHAPES.into_iter().zip(images) {
        let records = &image.records;
        let canonical = records.concat();
        physical(
            root,
            &format!("donor-{shape:?}"),
            &image.facts.file_sha256,
            &canonical,
            files,
        )?;
        for mask in 1..1u8 << records.len() {
            for loss in [Loss::Directory, Loss::Body, Loss::Both] {
                let mut damage = canonical.clone();
                let mut start = 0;
                for (i, window) in records.iter().enumerate() {
                    let next = start + window.len();
                    if mask & (1 << i) != 0 {
                        let span = match loss {
                            Loss::Directory => start..start + PAGE,
                            Loss::Body => start + PAGE..next,
                            Loss::Both => start..next,
                        };
                        damage[span].fill(0);
                    }
                    start = next;
                }
                let changed = sha256_hex(&damage);
                for pending in [0u8, 1, 8] {
                    let incident = r.faults.get(count).ok_or_else(|| bad("missing gap test"))?;
                    let dir = root.join(format!("gap-{count:03}"));
                    require(dir.symlink_metadata()?.is_dir(), "not a gap directory")?;
                    let end = records.len() * 8;
                    let positions = (0..end)
                        .filter(|p| mask & (1 << (p / 8)) != 0 || *p >= end - usize::from(pending))
                        .count();
                    let allowed = positions <= 8;
                    let (after, charge) = if allowed {
                        let bytes = records
                            .iter()
                            .enumerate()
                            .filter(|(i, _)| mask & (1 << i) != 0)
                            .map(|(_, v)| match loss {
                                Loss::Directory => PAGE,
                                Loss::Body => v.len() - PAGE,
                                Loss::Both => v.len(),
                            })
                            .sum::<usize>();
                        (&canonical, bytes)
                    } else {
                        (&damage, 0)
                    };
                    require(
                        incident.shape == shape
                            && incident.loss == loss
                            && incident.missing == mask
                            && incident.pending == pending
                            && incident.damaged_sha256 == changed
                            && incident.positions == positions as u64
                            && incident.transferred == charge as u64
                            && incident.restored == allowed,
                        "unpaid recovery positions, wrong copy or coverage decision",
                    )?;
                    physical(&dir, "before", &incident.damaged_sha256, &damage, files)?;
                    physical(&dir, "after", &incident.final_sha256, after, files)?;
                    count += 1;
                    restored += usize::from(allowed);
                    transferred += charge;
                }
            }
        }
        let gap = if records.len() > 1 {
            8 * (records.len() - 1)
        } else {
            0
        };
        by_kind.push(json!({"shape":shape,"full_tail_prior_positions_required":gap,
            "prior_bytes_per_member":records[..records.len()-1].iter().map(Vec::len).sum::<usize>()}));
    }
    require(r.faults.len() == count, "extra coverage incident")?;
    Ok(
        json!({"total":count,"restored":restored,"refused":count-restored,"transferred":transferred,"obligations":by_kind}),
    )
}

fn audit(root: &Path, r: &data::Report) -> Result<Value> {
    let mut result = prices::compare(&r.samples)?;
    let mut files = BTreeSet::new();
    let images = SHAPES
        .map(|s| oracle::image(r.domain, s))
        .into_iter()
        .collect::<Result<Vec<_>>>()?;
    for (i, s) in r.samples.iter().enumerate() {
        let dir = root.join(format!("pair-{i:03}"));
        require(dir.symlink_metadata()?.is_dir(), "not a pair directory")?;
        let image = &images[SHAPES
            .iter()
            .position(|shape| *shape == s.case.shape)
            .expect("generated case")];
        let bytes = image.records.concat();
        for (member, read) in s.reads.iter().enumerate() {
            require(
                read.facts == image.facts
                    && [read.open_ns, read.verify_ns, read.query_ns]
                        .into_iter()
                        .all(|n| (1..=120_000_000_000).contains(&n)),
                &format!("file sample {i}: changed hit, feed, retry, read bill or timing"),
            )?;
            physical(
                &dir,
                &format!("{member}.run"),
                &read.facts.file_sha256,
                &bytes,
                &mut files,
            )?;
        }
    }
    result["gaps"] = audit_gaps(root, r, &images, &mut files)?;
    let mut diagnostics = vec![];
    for (shape, image) in SHAPES.into_iter().zip(&images) {
        let reads = r
            .samples
            .iter()
            .filter(|s| s.case.shape == shape)
            .flat_map(|s| &s.reads)
            .collect::<Vec<_>>();
        let med = |f: fn(&data::Readback) -> u64| {
            median(&mut reads.iter().map(|x| f(x)).collect::<Vec<_>>())
        };
        let f = &image.facts;
        diagnostics.push(json!({"shape":shape,"members":reads.len(),"useful":image.useful,
            "window_bytes":image.records.iter().map(Vec::len).collect::<Vec<_>>(),
            "file_bytes":f.bytes,"page_bytes":f.directory_bytes,"audit_body_bytes":f.verified_body_bytes,
            "verified_prefixes":f.cuts.len(),"feed_bytes":f.feed_bytes,
            "queries":f.point_queries,"hits":f.point_hits,"point_bytes":f.point_bytes,
            "retry_bytes":f.retry_bytes,"changed_refusals":f.changed_refusals,
            "median_ns":{"open":med(|x|x.open_ns),"verify":med(|x|x.verify_ns),"queries":med(|x|x.query_ns)}}));
    }
    result["reads"] = json!(diagnostics);
    result["physical_files"] = json!(files.len());
    result["samples"] = json!(r.samples.len());
    result["schema"] = json!("qoredb-goals/verify-file/v1");
    result["qualification"] = json!("none");
    result["verified"] = json!(true);
    result["assumptions"] = json!([
        "Device prerequisite only. Prebuilt records on two local files, not independent power domains or an ACK.",
        "Direct uses a synchronized direct write; Buffered uses a write and data sync. Short writes are not credited.",
        "Split cut-only gives away all prior body service. Timings are observations, not verified hardware attestation.",
        "Fixed three-window archive over prior outcomes. Neither a serving lease nor an indefinitely maintained index.",
        "Recovery charges the union of missing and unresolved positions. No authority is granted by a repaired file."
    ]);
    Ok(result)
}

pub(super) fn verified(
    cli: &Cli,
    root: &Path,
    raw: &[u8],
    bin: &str,
) -> Result<(data::Report, Value)> {
    let report: data::Report = serde_json::from_slice(raw)?;
    require(
        report.schema == data::SCHEMA
            && report.profile == order::PROFILE
            && report.qualification == "none",
        "invalid file study",
    )?;
    pinned(
        Path::new(required(cli, bin)?),
        &report.binary_sha256,
        256 << 20,
    )?;
    let source = Path::new(required(cli, "wave")?);
    require(source.symlink_metadata()?.is_dir(), "not a wave directory")?;
    let wave: wave::Report = serde_json::from_slice(&pinned(
        &source.join("report.json"),
        &report.wave_sha256,
        4 << 20,
    )?)?;
    require(wave.domain == report.domain, "file study changed domain")?;
    pinned(
        Path::new(required(cli, "wave-bin")?),
        &wave.binary_sha256,
        256 << 20,
    )?;
    waves::replay(source, &wave)?;
    let result = audit(root, &report)?;
    Ok((report, result))
}

pub(super) fn run(cli: &Cli, root: &Path, raw: &[u8], pin: &str) -> Result<ExitCode> {
    let (report, mut result) = verified(cli, root, raw, "bin")?;
    result["report_sha256"] = json!(pin);
    result["wave_sha256"] = json!(report.wave_sha256);
    if cli.json {
        print_json(&result)?;
    } else {
        println!("Verified {} device samples · {pin}", report.samples.len());
    }
    Ok(ExitCode::SUCCESS)
}
