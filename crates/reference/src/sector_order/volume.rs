//! Cross-generation lookups over freshly captured irregular histories.
pub(crate) mod admit;
pub(crate) mod columns;
pub(crate) mod custody;
pub(crate) mod fence;
pub(crate) mod overlap;
pub(crate) mod pair;
pub(crate) mod readback;
pub(crate) mod retire;
use super::{
    Access, Instant, Meter, Path, Result, Select, StoreId, Value, checked, encode, fs, json, mkdir,
    ns, order, pinned, save, sha, sync,
};
use crate::value_order::source::irregular;
use order::sector::{projection, volume::*};
use qoredb::quorum::indexed::generation::sector::volume::{self, PinSet, Volume};

fn probe(i: usize, work: Work) -> (u8, u64, Select) {
    let cut = ((i * 997 + 17) % (SLOTS * GROUP + 1)) as u64;
    let key = match i % 5 {
        0..=1 => (i * 23 % 48) as u8,
        2 => 128 + (i * 37 % 48) as u8,
        3 => 175 + (i / 5 % 4) as u8,
        _ => (i * 103 % 255) as u8,
    };
    match work {
        Work::Latest => (key, cut, Select::Latest),
        Work::Effective => (
            key,
            cut,
            Select::Effective([7, 9, 10, 14, 19, 20, 23, 29][i % 8]),
        ),
        Work::Migration => {
            let id = [175, 176, 177, 178, 141, 225, 254][i % 7];
            (id, cut, Select::Effective([9, 14, 18, 28][i % 4]))
        }
    }
}

fn sweep(live: &Volume, meter: &Meter, work: Work, width: usize) -> Result<Sweep> {
    let mut charge = Charge::default();
    let mut docs = Vec::with_capacity(SLOTS * GROUP + 1);
    let access = if width == 512 {
        Access::Sector
    } else {
        Access::Page
    };
    let before = meter.snapshot()?;
    let start = Instant::now();
    for i in 0..=SLOTS * GROUP {
        let (key, cut, sel) = probe(i, work);
        let a = checked(live.point(key, cut, sel, access))?;
        charge.requests += 1;
        charge.keys += a.key_reads;
        charge.visits += a.considered as u64;
        for (n, b) in charge.data.iter_mut().zip(a.data) {
            *n += b;
        }
        if let Some(d) = &a.document {
            charge.hits += 1;
            let group = (d.id.transaction - 1) / SLOTS as u64;
            charge.earlier += u64::from(group < (cut - 1) / SLOTS as u64);
            charge.linked += u64::from(
                d.previous
                    .is_some_and(|p| (p.transaction - 1) / SLOTS as u64 != group),
            );
        }
        docs.push(a.document);
    }
    let elapsed_ns = ns(start);
    let after = meter.snapshot()?;
    Ok(Sweep {
        work,
        width,
        charge,
        elapsed_ns,
        before,
        after,
        answers_sha256: sha(&encode(&json!(docs))?),
    })
}

fn measure(dir: &Path, pin: &PinSet<'_>, meter: &Meter) -> Result<Vec<Open>> {
    let mut opens = vec![];
    let mut reference = vec![];
    for (missing, patches) in [(0, false), (0, true), (3, true), (3, false)] {
        let start = Instant::now();
        let v = checked(pin.open(dir, missing, patches))?;
        let elapsed_ns = ns(start);
        let a = v.alignment().ok_or("missing direct alignment")?;
        let mut sweeps = vec![];
        for (mode, work) in WORK.into_iter().enumerate() {
            let order = if (mode + opens.len()).is_multiple_of(2) {
                [512, 4096]
            } else {
                [4096, 512]
            };
            for width in order {
                let s = sweep(&v, meter, work, width)?;
                if reference.len() == mode {
                    reference.push(s.answers_sha256.clone());
                }
                if s.answers_sha256 != reference[mode] {
                    return Err("different cross-generation answer".into());
                }
                sweeps.push(s);
            }
        }
        opens.push(Open {
            missing,
            patches,
            elapsed_ns,
            alignment: [a.memory, a.offset, a.read],
            directory: v.description().to_vec(),
            sweeps,
        });
    }
    Ok(opens)
}

fn history(root: &Path, dense: bool, meter: &Meter) -> Result<History> {
    let dir = root.join(if dense { "scattered" } else { "sparse" });
    mkdir(&dir)?;
    let (series, source) = irregular(&dir.join("quorum"), dense)?;
    let rows = checked(series.canonical())?;
    drop(series);
    save(&dir.join("source.json"), &rows)?;
    let domain = StoreId(source.domain);
    let start = Instant::now();
    let files = checked(volume::pack(domain, EPOCH, &rows))?;
    let build_ns = ns(start);
    drop(rows);
    let cold = dir.join("volume");
    mkdir(&cold)?;
    let start = Instant::now();
    for (role, p) in files.packs.iter().enumerate() {
        save(&cold.join(format!("{role}.pack")), p)?;
    }
    for copy in 0..3 {
        save(&cold.join(format!("{copy}.keys")), &files.routes)?;
    }
    sync(&cold)?;
    for copy in 0..3 {
        save(&cold.join(format!("{copy}.root")), &files.root)?;
    }
    sync(&cold)?;
    sync(&dir)?;
    let install_ns = ns(start);
    let root_sha256 = sha(&files.root);
    drop(files);
    let pin = PinSet {
        domain,
        epoch: EPOCH,
        generations: GROUP,
        root_sha256: &root_sha256,
    };
    if encode(&Meter::discover(&cold)?.device())? != encode(&meter.device())? {
        return Err("device moved".into());
    }
    let opens = measure(&cold, &pin, meter)?;
    Ok(History {
        dense,
        source,
        root_sha256,
        build_ns,
        install_ns,
        opens,
    })
}

pub(crate) fn run(prior: &Path, pin: &str, root: &Path) -> Result<Value> {
    let raw = pinned(&prior.join("report.json"), pin, 4 << 20)?;
    let r: projection::Report = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    if r.schema != projection::SCHEMA
        || r.profile != order::PROFILE
        || r.qualification != "none"
        || r.indexes.len() != 16
    {
        return Err("wrong route experiment".into());
    }
    mkdir(root)?;
    let meter = Meter::discover(root)?;
    let mut histories = vec![];
    for dense in [false, true] {
        histories.push(history(root, dense, &meter).map_err(|e| format!("dense={dense}: {e}"))?);
    }
    let report = Report {
        schema: SCHEMA.into(),
        profile: order::PROFILE.into(),
        qualification: "none".into(),
        binary_sha256: sha(&std::env::current_exe()
            .and_then(fs::read)
            .map_err(|e| e.to_string())?),
        routes_sha256: pin.to_owned(),
        device: meter.device(),
        histories,
    };
    let bytes = encode(&report)?;
    save(&root.join("report.json"), &bytes)?;
    sync(root)?;
    Ok(
        json!({"schema":SCHEMA,"qualification":"none","sha256":sha(&bytes),"histories":report.histories.len()}),
    )
}
