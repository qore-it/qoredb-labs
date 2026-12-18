use super::*;

pub(super) fn verify(cli: &Cli, root: &Path, r: &data::Report, pin: &str) -> Result<Value> {
    let path = Path::new(required(cli, "scan")?);
    let digest = required(cli, "scan-sha256")?;
    require(
        path.symlink_metadata()?.is_dir(),
        "not a scan report directory",
    )?;
    let raw = pinned(&path.join("report.json"), digest, 2 << 20)?;
    let scan: data::Scans = serde_json::from_slice(&raw)?;
    require(
        scan.schema == data::SCAN_SCHEMA
            && scan.source_sha256 == pin
            && scan.qualification == "none",
        "wrong scan source",
    )?;
    pinned(
        Path::new(required(cli, "scan-bin")?),
        &scan.binary_sha256,
        256 << 20,
    )?;
    let mut passes = scan.passes.iter();
    let mut results = vec![];
    for h in &r.histories {
        for a in &h.layouts {
            let dir = root.join(format!(
                "{:?}/{:?}-{}-{}",
                h.shape, a.layout, a.cohorts, a.k
            ));
            let mut duration = [0u64; 2];
            let mut pages = [0u64; 2];
            let mut roots = 0;
            let mut lost = 0;
            for (i, c) in a.cases.iter().enumerate() {
                let files = dir.join(i.to_string());
                let length = files.join("0.root").symlink_metadata()?.len();
                roots += length;
                let stripes = files.join("0.pack").symlink_metadata()?.len() / PAGE as u64;
                for (at, mask) in [0u8, 3].into_iter().enumerate() {
                    let p = passes.next().ok_or_else(|| bad("missing scan"))?;
                    let charged = std::array::from_fn(|role| {
                        if role < a.k + 2 && mask & (1 << role) == 0 {
                            stripes
                        } else {
                            0
                        }
                    });
                    require(
                        p.root_sha256 == c.root_sha256
                            && p.omitted == mask
                            && p.values_sha256 == c.sweeps[1].values_sha256,
                        "different scan binding or exported versions",
                    )?;
                    require(
                        p.root_bytes == length
                            && p.pages == charged
                            && p.missing_pages == u64::from(mask.count_ones()) * stripes
                            && (1..=CLOCK).contains(&p.elapsed_ns),
                        "unpaid scan page, absent credit or clock",
                    )?;
                    duration[at] += p.elapsed_ns;
                    pages[at] += charged.iter().sum::<u64>();
                    lost += p.missing_pages;
                }
            }
            results.push(
                json!({"shape":h.shape,"k":a.k,"layout":a.layout,"cohorts":a.cohorts,
                "root_bytes":roots,"pages":pages[0],"elapsed_ns":duration[0],
                "degraded_pages":pages[1],"degraded_ns":duration[1],"unavailable_pages":lost}),
            );
        }
    }
    require(passes.next().is_none(), "unaccounted cold scan")?;
    Ok(json!({"scan_sha256":digest,"passes":scan.passes.len(),"layouts":results}))
}
