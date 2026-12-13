use super::*;

fn reference(cold: &[Vec<u8>], dir: &Path) -> Result<(Vec<Value>, Value)> {
    let base = dir.join("service");
    fs::create_dir(&base)?;
    history::create(&base, cold)?;
    let mut service = vec![];
    for i in 0..COUNT {
        service.push(history::step(&base, cold, i)?);
    }
    Ok((service, history::finish(&base, cold)?))
}

fn expected(c: Cell, i: usize, original: &[Vec<u8>; 4], size: usize) -> Result<Work> {
    let mut masks = [0u8; 4];
    let reuse = c.reuse && i.is_multiple_of(2);
    if !reuse {
        let rotation = i / if c.reuse { 2 } else { 1 };
        for (z, p) in c.layout.recipe(c.lost, c.omit(), rotation)? {
            masks[z] |= 1 << p;
        }
    }
    let remote = masks.map(|b| b.count_ones() as usize * size);
    let source = remote.iter().sum::<usize>();
    let volume = if reuse {
        0
    } else {
        match c.layout {
            Layout::Four | Layout::Pair => EXTENT,
            Layout::Three => 3 * EXTENT / 4,
            Layout::Access if !c.absent => 3 * EXTENT / 4,
            Layout::Edge if !c.absent => 3 * EXTENT / 5,
            _ => EXTENT,
        }
    };
    if source != volume || remote[c.lost] != 0 || c.absent && remote[c.slow] != 0 {
        return Err("unexpected helper access".into());
    }
    Ok(Work {
        masks,
        remote,
        local: if reuse { EXTENT } else { 0 },
        written: original[c.lost].len(),
        digest: hex(&original[c.lost]),
    })
}

pub fn verify(path: &Path, dir: &Path) -> Result<()> {
    let bytes = fs::read(path)?;
    let mut r: Value = serde_json::from_slice(&bytes)?;
    if !r.is_object() || serde_json::to_vec(&r)? != bytes {
        return Err("noncanonical file evidence".into());
    }
    let rows = r["cases"].take();
    let codes = r["codes"].take();
    let cold: Vec<_> = (0..COUNT).map(history::extent).collect();
    let canonical: Vec<_> = cold.iter().map(|b| hex(b)).collect();
    if r != json!({"cases":null,"codes":null,"schema":"qoredb-repair/files/v1","plan_sha256":hex(SPEC),
            "qualification_evidence":false,"canonical":canonical,"checks":history::controls(&cold)?})
        || rows.as_array().map(Vec::len) != Some(240)
        || codes.as_array().map(Vec::len) != Some(5)
    {
        return Err("invalid controls, profile or case count".into());
    }
    fs::create_dir(dir)?;
    let (service, finished) = reference(&cold, dir)?;
    let mut verified = 0;
    let mut summary = vec![];
    for (idx, layout) in ALL.into_iter().enumerate() {
        let code = frontier::check(layout, &cold[0])?;
        if codes[idx] != code {
            return Err("wrong generator or access frontier".into());
        }
        let file: Vec<[Vec<u8>; 4]> = cold
            .iter()
            .map(|d| layout.encode(d).map(|a| a.map(|p| p.concat())))
            .collect::<std::result::Result<_, _>>()?;
        let cell = Cell {
            layout,
            lost: 0,
            slow: 1,
            absent: false,
            reuse: false,
        };
        let mut m = storage::seed(&dir.join(format!("layout-{idx}")), cell, &cold)?;
        let n = file[0][0].len();
        let mut remote = [0usize; 4];
        let mut local = 0;
        for lost in 0..4 {
            for slow in 0..4 {
                if lost == slow {
                    continue;
                }
                for flags in 0..4 {
                    let c = Cell {
                        layout,
                        lost,
                        slow,
                        absent: flags & 2 != 0,
                        reuse: flags & 1 != 0,
                    };
                    m.cell = c;
                    let manifest = serde_json::to_vec(&m)?;
                    let mut work = vec![];
                    for (i, original) in file.iter().enumerate() {
                        let w = expected(c, i, original, m.size)?;
                        for (total, x) in remote.iter_mut().zip(w.remote) {
                            *total += x;
                        }
                        local += w.local;
                        work.push(w);
                    }
                    let target = json!({"cell":c,"manifest_sha256":hex(&manifest),"fault_controls":lost==0 && slow==1 && flags==3,
                        "signal":9,"work":work,"service":service,"finished":finished,
                        "counts":{"manifest_bytes":manifest.len(),"repair_syncs":48,"resume_read":6*n,
                            "service_source_read":48*n,"final_pair_read":24*n,"oracle_read":12*n,"service_receipt_syncs":26}});
                    if rows[verified] != target {
                        let fields: Vec<_> = target
                            .as_object()
                            .unwrap()
                            .keys()
                            .filter(|k| rows[verified][*k] != target[*k])
                            .collect();
                        return Err(format!("case {verified}: evidence mismatch {fields:?}").into());
                    }
                    verified += 1;
                }
            }
        }
        let report = &code["report"];
        let mut miss = [0; 2];
        for e in report["access"].as_array().unwrap() {
            let zones = e["available"].as_u64().unwrap().count_ones();
            if zones == 2 || zones == 3 {
                let worst = e["data_reads"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_u64().unwrap())
                    .max()
                    .unwrap();
                let k = (3 - zones) as usize;
                miss[k] = miss[k].max(worst);
            }
        }
        summary.push(
            json!({"layout":layout,"miss":miss,"remote":remote,"local":local,
            "subset_checks":4*(1<< (m.width*3)),"witnesses":code["witnesses"],
            "packet_bytes":m.size,"zone_bytes":n*COUNT,"source_count":m.width}),
        );
    }
    println!(
        "{}",
        json!({"cases":verified,"steps":verified*COUNT,"codes":summary,
        "checks":r["checks"],"service":service,"finished":finished,"files_sha256":hex(&bytes)})
    );
    Ok(())
}
