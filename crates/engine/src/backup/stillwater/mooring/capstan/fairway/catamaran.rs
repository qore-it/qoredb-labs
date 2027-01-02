//! One provisional view, with durability only at the two checked destinations.
mod projection;
mod tests;

use super::{
    BAD, CACHE, Mode, Overlay, Report, Result, Rotation, Selection, Store, Trace, Value, Variant,
    basin::Window, crosswind, digest, ensure, json, scratch,
};
use crate::backup::{encode_hex, stream, sync_dir};
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
};

pub(super) const PLAN: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/research/catamaran-protocol.md"
));

pub(super) const ORDER: [(Variant, bool); 8] = {
    use Variant::{Serial, Twin};
    [
        (Serial, false),
        (Twin, false),
        (Twin, true),
        (Serial, true),
        (Serial, true),
        (Twin, true),
        (Twin, false),
        (Serial, false),
    ]
};

pub(super) struct Charge(projection::Usage);

impl Charge {
    pub(super) fn peak_bytes(&self) -> u64 {
        self.0.peak_bytes()
    }
}

pub(super) fn open(source: &Path) -> Result<(Store, Charge)> {
    let (store, usage) = projection::open(source)?;
    Ok((store, Charge(usage)))
}

pub(super) fn save(dir: &Path, row: &mut Value, trace: &Trace, rotation: &Rotation) -> Result<()> {
    let rounds = rotation
        .window
        .as_ref()
        .ok_or(BAD)?
        .rounds(trace.window().0);
    let credits = trace.fold_credits();
    let raw = serde_json::to_vec(&json!({"rounds":rounds,"folds":credits})).map_err(|_| BAD)?;
    ensure(raw.len() <= 1 << 20, BAD)?;
    let mut file = File::create_new(dir.join("publication.json"))?;
    file.write_all(&raw)?;
    file.sync_all()?;
    sync_dir(dir)?;
    row["publication_sha256"] = json!(digest(&raw));
    Ok(())
}

// The immutable source, local applied index and local window supply every
// byte. The expected selection is a fence, not a substitute for missing data.
pub(super) fn local(source: &Path, base: &Report, selected: &Selection) -> Result<Store> {
    let window = Window::local(source)?;
    ensure(
        window.selected == *selected && selected.tip.base == base.sha256,
        BAD,
    )?;
    let mut index = Overlay::open(source)?;
    ensure(window.apply(&mut index)? == 2, BAD)?;
    let path = source.join("rebuilt");
    fs::create_dir(&path)?;
    let destination = path.join(crate::STORE_FILE);
    let mut out = File::create_new(&destination)?;
    let (bytes, hash) = stream(
        File::open(source.join(crate::STORE_FILE))?,
        base.physical_bytes,
        Some(&mut out),
    )?;
    ensure(
        bytes == base.physical_bytes && encode_hex(&hash) == base.sha256,
        BAD,
    )?;
    out.sync_all()?;
    drop(out);
    sync_dir(&path)?;
    sync_dir(source)?;
    ensure(
        stream(File::open(&destination)?, bytes, None)? == (bytes, hash),
        BAD,
    )?;
    index.materialize(&path)?;
    Store::open(path, CACHE)
}

#[test]
#[ignore = "ordered release-only 100 GB panel, new private history required"]
fn panel() -> Result<()> {
    let root = scratch::directory();
    let index = std::env::var("QOREDB_CATAMARAN_ARM")
        .unwrap()
        .parse::<usize>()
        .unwrap();
    let &(writer, busy) = ORDER.get(index).ok_or(BAD)?;
    let plan = digest(PLAN);
    scratch::record(
        &root,
        &format!("started-{index}.json"),
        &json!({
            "index":index,"mode":"Paced","variant":format!("{writer:?}"),"busy":busy,
            "lane":"Separate","policy":"Overlap","protocol":plan,
        }),
    );
    let mut row = crosswind::run_cell(
        &root,
        &plan,
        "catamaran",
        Mode::Paced,
        crosswind::Profile::catamaran(index),
    )
    .inspect_err(|error| {
        scratch::record(
            &root,
            &format!("failed-{index}.json"),
            &json!({"index":index,"error":error.to_string()}),
        );
    })?;
    scratch::record(&root, &format!("catamaran-{index}.json"), &row);
    row.as_object_mut().ok_or(BAD)?.remove("base");
    println!("\nCatamaran detail: {row}");
    Ok(())
}
