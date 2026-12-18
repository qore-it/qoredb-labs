//! Verify a fresh voter binding separately from a fresh storage-owner check.
use super::*;
use order::{
    mount::{self as data, Work},
    wave::SHAPES,
};
use std::collections::BTreeSet;

mod oracle;
pub(super) mod price;
mod restart;
#[cfg(test)]
mod tests;
mod topology;

const PAGE: u64 = 4096;
const LIMIT: u64 = 120_000_000_000;
type Files = BTreeSet<(u64, u64)>;

fn bill(pages: &[usize], roles: &[usize], k: usize) -> Work {
    let mut work = Work::default();
    for &page in pages {
        work.pages += 1;
        let role = page % k;
        if k == 1 {
            work.roles[roles[0]] += 1;
        } else if roles.contains(&role) {
            work.roles[role] += 1;
        } else {
            work.decoded += 1;
            for &i in &roles[..k] {
                work.roles[i] += 1;
            }
        }
    }
    work.physical = work.roles.iter().sum();
    work
}

fn inventory(
    dir: &Path,
    l: &data::Layout,
    expected: &oracle::Expected,
    files: &mut Files,
) -> Result<()> {
    require(
        dir.symlink_metadata()?.is_dir() && fs::read_dir(dir)?.count() == l.k + 5,
        "redirected or changed holder inventory",
    )?;
    require(
        l.root_sha256 == sha256_hex(&expected.root) && l.packs.len() == l.k + 2,
        "untrusted directory or holder count",
    )?;
    for role in 0..3 {
        file::physical(
            dir,
            &format!("{role}.root"),
            &l.root_sha256,
            &expected.root,
            files,
        )?;
    }
    for (role, (pack, raw)) in l.packs.iter().zip(&expected.packs).enumerate() {
        file::physical(dir, &format!("{role}.pack"), pack, raw, files)?;
    }
    Ok(())
}

fn inspect(
    l: &data::Layout,
    image: &file::oracle::Expected,
    expected: &oracle::Expected,
) -> Result<Value> {
    let k = l.k;
    require(
        l.cases.len() == 1 << (k + 2)
            && (1..=LIMIT).contains(&l.install_ns)
            && (1..=LIMIT).contains(&l.build_ns),
        "missing case, construction or installation",
    )?;
    let facts = &image.facts;
    let cuts = sha256_hex(&serde_json::to_vec(&facts.cuts)?);
    let audit = (0..facts.bytes as usize / PAGE as usize).collect::<Vec<_>>();
    let mut mounts = vec![];
    let mut owner_times = vec![];
    let mut audits = vec![];
    let mut worst = 0;
    let mut degraded = 0;
    let mut verified = 0;
    let mut all_bytes = 0;
    let mut physical_pages = 0;
    for (mask, c) in l.cases.iter().enumerate() {
        let roles = (0..k + 2)
            .filter(|r| mask & (1 << r) != 0)
            .collect::<Vec<_>>();
        let count = if roles.len() >= k { 2 } else { 0 };
        let cost = if roles.first().is_some_and(|r| *r < 3) {
            PAGE + roles.len() as u64 * expected.packs[0].len() as u64
        } else {
            0
        };
        require(
            usize::from(c.live) == mask
                && c.readers.len() == count
                && c.owner_bytes == cost
                && c.owner_ns <= LIMIT
                && (cost == 0 || c.owner_ns > 0),
            "wrong loss mask, admission or owner verification charge",
        )?;
        verified += cost;
        if count == 0 {
            continue;
        }
        owner_times.push(c.owner_ns);
        if roles.len() == k + 2 {
            all_bytes = cost;
        }
        let feed = bill(&expected.feed_pages, &roles, k);
        let retry = bill(&expected.retry_pages, &roles, k);
        let point = bill(&expected.hit_pages, &roles, k);
        let sweep = bill(&audit, &roles, k);
        for r in &c.readers {
            require(
                r.root_role == roles[0]
                    && r.cuts_sha256 == cuts
                    && r.retry_sha256 == facts.retry_sha256
                    && r.point_sha256 == facts.point_sha256,
                "wrong surviving root, history, observation or retry",
            )?;
            require(
                r.feed == feed && r.point == point && r.retry == retry && r.audit == sweep,
                "unpaid holder reads or incorrect decode",
            )?;
            require(
                [r.mount_ns, r.audit_ns, r.query_ns]
                    .into_iter()
                    .all(|n| (1..=LIMIT).contains(&n)),
                "bad reader timing",
            )?;
            mounts.push(r.mount_ns);
            audits.push(r.audit_ns);
            physical_pages += point.physical + feed.physical + retry.physical + sweep.physical;
        }
        if roles.len() == k {
            worst = worst.max(point.physical);
            degraded += 1;
        }
    }
    let active = mounts.len() / 2;
    let page_sum = expected.packs.iter().map(Vec::len).sum::<usize>();
    Ok(json!({
        "shape":l.shape,"k":k,"cases":l.cases.len(),"admitted":active,"refused":l.cases.len()-active,"two_missing":degraded,
        "readers":mounts.len(),"root_copies":3,"published_bytes":page_sum+3*PAGE as usize,
        "source_bytes":facts.bytes,"owner_bytes_all_live":all_bytes,"owner_bytes_minimum":PAGE+k as u64*expected.packs[0].len() as u64,
        "owner_bytes_all_cases":verified,"root_bytes_per_mount":PAGE,"prior_directory_bytes":facts.directory_bytes,
        "point_hits":facts.point_hits,"queries":facts.point_queries,"prefixes":facts.cuts.len(),"retries":facts.changed_refusals,
        "clean_point_pages":expected.hit_pages.len(),"worst_point_pages":worst,
        "total_physical_pages":physical_pages,"build_ns":l.build_ns,"install_ns":l.install_ns,
        "median_ns":{"mount":median(&mut mounts),"cold_owners":median(&mut owner_times),"audit":median(&mut audits)}
    }))
}

fn replay(root: &Path, r: &data::Report, device_ns: u64) -> Result<Value> {
    require(r.layouts.len() == 4 * SHAPES.len(), "wrong layout count")?;
    let mut files = Files::new();
    let mut rows = vec![];
    let mut inputs = vec![];
    for (i, shape) in SHAPES.into_iter().enumerate() {
        let image = file::oracle::image(r.domain, shape)?;
        for k in 1..=4 {
            let l = &r.layouts[i * 4 + k - 1];
            require(
                l.shape == shape && l.k == k && l.epoch == data::EPOCH,
                "changed mount schedule or generation",
            )?;
            let dir = root.join(format!("{shape:?}-{k}"));
            let expected = oracle::build(r.domain, k, l.epoch, &image.records)?;
            inventory(&dir, l, &expected, &mut files)?;
            rows.push(inspect(l, &image, &expected)?);
            if k == 1 {
                inputs.push(price::Input {
                    shape,
                    useful: image.useful,
                    bytes: image.facts.bytes,
                    hits: image.facts.point_hits,
                    pages: expected.hit_pages.len() as u64,
                });
            }
        }
    }
    let prices = price::grid(&inputs, device_ns)?;
    Ok(
        json!({"schema":"qoredb-goals/verify-mount/v1","qualification":"none","verified":true,
            "file_sha256":r.file_sha256,"files":files.len(),"layouts":rows,"placement":topology::check()?,"capacity":prices,
            "owner_restart":restart::bounds(&inputs)?,"device_ns":device_ns,"limitations":[
            "Closed generated history and cooperating holders on one local filesystem. These are not votes or independent sites.",
            "Each admitted pair loads the selected root twice after paid live custody. Cold owners verify every supplied fragment.",
            "Counts are file pages requested, not device reads. Timings are observations, not attested.",
            "Provision and latency sensitivities do not qualify a joint service."
        ]}),
    )
}

pub(super) fn verified(cli: &Cli, root: &Path, raw: &[u8], bin: &str) -> Result<Value> {
    let r: data::Report = serde_json::from_slice(raw)?;
    require(
        r.schema == data::SCHEMA && r.qualification == "none" && r.profile == order::PROFILE,
        "invalid mount study",
    )?;
    pinned(Path::new(required(cli, bin)?), &r.binary_sha256, 256 << 20)?;
    let source = Path::new(required(cli, "file")?);
    require(
        source.symlink_metadata()?.is_dir(),
        "not an indexed trial directory",
    )?;
    let bytes = pinned(&source.join("report.json"), &r.file_sha256, 4 << 20)?;
    let (prior, _) = file::verified(cli, source, &bytes, "file-bin")?;
    require(prior.domain == r.domain, "different source domain")?;
    let device = prior
        .samples
        .iter()
        .flat_map(|s| &s.timing.rounds)
        .map(|r| {
            r.cut
                .iter()
                .map(|t| t.finish_ns - t.start_ns)
                .max()
                .expect("two members")
        })
        .min()
        .ok_or_else(|| bad("missing device baseline"))?;
    replay(root, &r, device)
}

pub(super) fn run(cli: &Cli, root: &Path, raw: &[u8], pin: &str) -> Result<ExitCode> {
    let mut receipt = verified(cli, root, raw, "bin")?;
    receipt["report_sha256"] = json!(pin);
    if cli.json {
        print_json(&receipt)?;
    } else {
        println!(
            "Verified {} protected file layouts · {pin}",
            receipt["layouts"]
                .as_array()
                .expect("checked layouts")
                .len()
        );
    }
    Ok(ExitCode::SUCCESS)
}
