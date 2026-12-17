//! Read a single selected generation under every subset of available custodians.
use crate::{
    Result, encode,
    file_order::{build, pinned},
    mkdir, ns, save, sha,
};
use qoredb::{
    handoff::branches::Select,
    quorum::{
        Failure,
        indexed::{
            Image, Reader,
            mount::{Bundle, Mount, Work},
        },
    },
};
use qoredb_goals::order::{
    self, file,
    mount::{self, Case, EPOCH, Layout, Readback, Report},
    wave::{self, Shape},
};
use qoredb_reference::checked;
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    path::Path,
    time::Instant,
};

fn io<T>(result: std::io::Result<T>) -> Result<T> {
    result.map_err(|e| e.to_string())
}

fn bill(w: Work) -> mount::Work {
    mount::Work {
        pages: w.pages,
        decoded: w.decoded,
        physical: w.physical,
        roles: w.roles,
    }
}

fn probe(
    mut mounted: Mount<'_>,
    image: &Image,
    root_role: usize,
    mount_ns: u64,
) -> Result<Readback> {
    let end = mounted.tip().slot;
    if mounted.take_work() != Work::default() {
        return Err("payload work on warm mount".into());
    }
    let start = Instant::now();
    let mut cuts = vec![];
    for through in 0..=end {
        cuts.push(sha(&encode(&checked(mounted.feed(through))?)?));
    }
    let feed = bill(mounted.take_work());
    let mut docs = vec![];
    for through in 0..=end {
        for key in (0..48).chain(128..176).chain([63, 254]) {
            for select in [Select::Latest, Select::Effective(1), Select::Effective(10)] {
                let doc = checked(mounted.point(through, key, select))?;
                docs.push((through, key, select, doc));
            }
        }
    }
    let point = bill(mounted.take_work());
    let mut decisions = vec![];
    for (at, (id, raw)) in image.bindings.iter().enumerate() {
        if checked(mounted.retry(at as u64, *id, raw))?.is_some()
            || mounted.retry(end, *id, b"changed") != Err(Failure::Invalid)
        {
            return Err("future or unbound receipt".into());
        }
        decisions.push(checked(mounted.retry(end, *id, raw))?.ok_or("missing retry")?);
    }
    if checked(mounted.retry(end, 999, b"absent"))?.is_some()
        || mounted.feed(end + 1) != Err(Failure::Stale)
    {
        return Err("out of bounds".into());
    }
    let retry = bill(mounted.take_work());
    let query_ns = ns(start);
    let start = Instant::now();
    checked(mounted.audit())?;
    let audit_ns = ns(start);
    Ok(Readback {
        root_role,
        mount_ns,
        query_ns,
        audit_ns,
        feed,
        point,
        retry,
        audit: bill(mounted.take_work()),
        cuts_sha256: sha(&encode(&cuts)?),
        point_sha256: sha(&encode(&json!(docs))?),
        retry_sha256: sha(&encode(&json!(decisions))?),
    })
}

fn challenge(dir: &Path, image: &Image, b: &Bundle, k: usize, live: u8) -> Result<Case> {
    let start = Instant::now();
    let selected = &b.selection;
    let first = live.trailing_zeros() as usize;
    let mut owners = vec![];
    let mut owner_bytes = 0;
    if first < 3 {
        let book = checked(selected.directory(dir, first))?;
        owner_bytes += 4096;
        for i in 0..k + 2 {
            if live & (1 << i) != 0 {
                let o = checked(book.attest(dir, i))?;
                owner_bytes += o.verified_bytes();
                owners.push(o);
            }
        }
    }
    let owner_ns = ns(start);
    let available = owners.iter().collect::<Vec<_>>();
    let mut readers = vec![];
    for _ in 0..2 {
        let start = Instant::now();
        let mounted = selected.mount(dir, &available);
        let mount_ns = ns(start);
        if (live.count_ones() as usize) < k {
            if !matches!(mounted, Err(Failure::Unavailable)) {
                return Err("unavailable prefix counted".into());
            }
        } else {
            readers.push(probe(checked(mounted)?, image, first, mount_ns)?);
        }
    }
    Ok(Case {
        live,
        owner_ns,
        owner_bytes,
        readers,
    })
}

fn layout(root: &Path, shape: Shape, k: usize, reader: &Reader, image: &Image) -> Result<Layout> {
    let start = Instant::now();
    let b = checked(reader.protect(k, EPOCH))?;
    let build_ns = ns(start);
    let dir = root.join(format!("{shape:?}-{k}"));
    let start = Instant::now();
    mkdir(&dir)?;
    for (role, pack) in b.packs.iter().enumerate() {
        save(&dir.join(format!("{role}.pack")), pack)?;
    }
    io(File::open(&dir).and_then(|f| f.sync_all()))?;
    for role in 0..3 {
        save(&dir.join(format!("{role}.root")), &b.root)?;
    }
    for d in [&dir, root] {
        io(File::open(d).and_then(|f| f.sync_all()))?;
    }
    let install_ns = ns(start);
    let cases = (0..1u8 << (k + 2))
        .map(|mask| challenge(&dir, image, &b, k, mask))
        .collect::<Result<_>>()?;
    Ok(Layout {
        shape,
        k,
        epoch: EPOCH,
        root_sha256: sha(&b.root),
        packs: b.packs.iter().map(|p| sha(p)).collect(),
        build_ns,
        install_ns,
        cases,
    })
}

pub fn run(input: &Path, pin: &str, history: &Path, root: &Path) -> Result<Value> {
    let raw = pinned(&input.join("report.json"), pin, 4 << 20)?;
    let file: file::Report = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    let wave = pinned(&history.join("report.json"), &file.wave_sha256, 4 << 20)?;
    let source: wave::Report = serde_json::from_slice(&wave).map_err(|e| e.to_string())?;
    if file.schema != file::SCHEMA
        || file.domain != source.domain
        || file.profile != order::PROFILE
        || file.qualification != "none"
        || source.schema != wave::SCHEMA
        || source.qualification != "none"
        || !file.samples.iter().map(|s| s.case).eq(file::schedule())
    {
        return Err("unexpected file source".into());
    }
    mkdir(root)?;
    let mut layouts = vec![];
    for shape in wave::SHAPES {
        let image = build(history, &source, shape)?;
        let src = input.join(format!("donor-{shape:?}"));
        let reader = checked(Reader::open(io(File::open(&src))?, &image.anchor))?;
        let mut sample = file
            .samples
            .iter()
            .filter(|s| s.case.shape == shape)
            .flat_map(|s| &s.reads);
        let stamp = sha(&image.records.concat());
        if !sample.all(|r| r.facts.file_sha256 == stamp) {
            return Err("source does not match archive".into());
        }
        for k in 1..=4 {
            layouts.push(layout(root, shape, k, &reader, &image)?);
        }
    }
    let report = Report {
        schema: mount::SCHEMA.into(),
        profile: order::PROFILE.into(),
        qualification: "none".into(),
        binary_sha256: sha(&io(std::env::current_exe().and_then(fs::read))?),
        file_sha256: pin.into(),
        domain: file.domain,
        layouts,
    };
    let raw = encode(&report)?;
    save(&root.join("report.json"), &raw)?;
    Ok(
        json!({"schema":mount::SCHEMA,"sha256":sha(&raw),"layouts":report.layouts.len(),"qualification":"none"}),
    )
}
