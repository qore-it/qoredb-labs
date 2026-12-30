//! Tamper, missing evidence, held reader and revocation refusals.
use super::codec::{HOT, Page, SHARDS, map_name, shard};
use super::install;
use super::map::Map;
use super::root::{Result, Root, digest, err, page_path};
use super::trial::Trial;
use std::fs;

pub struct Negative {
    pub fault_refusals: Vec<&'static str>,
}

// Challenge actual admission, separately from the end-to-end audit.
pub fn bad_flush(trial: &mut Trial, plan: &super::files::Plan) {
    let mut bad = plan.clone();
    let s = &mut bad.after.shards[HOT];
    let mut wrong = Vec::new();
    for (i, d) in s.pages.iter().enumerate() {
        let bytes = fs::read(page_path(trial.cold, HOT, d.page)).unwrap();
        let page = Page::decode(bytes.as_slice().try_into().unwrap()).unwrap();
        for (k, _) in page.entries {
            wrong.push((k.to_vec(), ((i + 1) % s.pages.len()) as u8));
        }
    }
    s.map = Map::build(&wrong, s.pages.len() as u8).unwrap().encode();
    err(trial.publish(&bad), "wrong label");
    let mut bad = plan.clone();
    bad.after.seals[0][0] ^= 1;
    err(trial.publish(&bad), "flush boundary");
    let mut bad = plan.clone();
    let last = bad.after.shards[HOT].pages.last_mut().unwrap();
    let path = page_path(trial.cold, HOT, last.page);
    let saved = fs::read(&path).unwrap();
    let mut page = Page::decode(saved.as_slice().try_into().unwrap()).unwrap();
    page.entries.last_mut().unwrap().1 += 1;
    let changed = page.encode().unwrap();
    last.digest = digest(&changed);
    fs::write(&path, changed).unwrap();
    err(trial.publish(&bad), "membership changed");
    fs::write(&path, saved).unwrap();
    trial.meter.fault_write += 1024;
    assert_eq!(trial.root, plan.before);
    trial.gate.check_root(&trial.root).unwrap();
}

fn page_with_entries(trial: &Trial, si: usize) -> Option<(usize, u32, Page, Vec<u8>)> {
    for (pi, desc) in trial.root.shards[si].pages.iter().enumerate() {
        let raw = fs::read(page_path(trial.cold, si, desc.page)).unwrap();
        let page = Page::decode(raw.as_slice().try_into().unwrap()).unwrap();
        if page.entries.len() > 1 {
            return Some((pi, desc.page, page, raw));
        }
    }
    None
}

pub fn run(
    trial: &mut Trial,
    split_before: &Root,
    ordered: &[super::codec::Capsule],
) -> Result<Negative> {
    let mut refused = Vec::new();
    let home = trial.open_site(0)?;
    let pending = home.resolve(&trial.gate, false, "rq/0036", &mut trial.meter)?;
    let name = map_name("rq/0036", false)?;
    let si = shard(&name);
    let map = Map::decode(&trial.root.shards[si].map).map_err(|_| "bad map")?;
    let page = trial.root.shards[si].pages[usize::from(map.get(&name))].page;
    let path = page_path(trial.cold, si, page);
    let original = fs::read(&path).unwrap();
    fs::remove_file(&path).unwrap();
    trial.meter.fault_write += original.len() as u64;
    err(home.finish(&trial.gate, pending, None), "lost-bytes");
    fs::write(&path, &original).unwrap();
    refused.push("held reader lost bytes");

    let capsules = fs::read(trial.cold.join("capsules.bin")).unwrap();
    let mut bad = capsules.clone();
    bad[20] ^= 1;
    fs::write(trial.cold.join("capsules.bin"), &bad).unwrap();
    trial.meter.fault_write += 1;
    let corrupt = trial.open_site(0)?;
    err(
        corrupt.resolve(&trial.gate, false, "rq/0001", &mut trial.meter),
        "corrupt-caps",
    );
    fs::write(trial.cold.join("capsules.bin"), &capsules).unwrap();
    trial.meter.fault_write += capsules.len() as u64;
    refused.push("corrupt capsule");

    let first = trial.root.shards[0].pages[0].clone();
    let first_path = page_path(trial.cold, 0, first.page);
    let first_bytes = fs::read(&first_path).unwrap();
    let mut damaged = first_bytes.clone();
    damaged[100] ^= 1;
    fs::write(&first_path, &damaged).unwrap();
    trial.meter.fault_write += 1;
    err(
        install::validate_files(&trial.root, trial.cold, ordered, &mut trial.meter),
        "bad-seal",
    );
    fs::remove_file(&first_path).unwrap();
    err(
        install::validate_files(&trial.root, trial.cold, ordered, &mut trial.meter),
        "miss-page",
    );
    fs::write(&first_path, &first_bytes).unwrap();
    refused.push("corrupt and missing page");

    fs::write(
        trial.cold.join("capsules.bin"),
        &capsules[..capsules.len() - 1],
    )
    .unwrap();
    err(
        install::validate_files(&trial.root, trial.cold, ordered, &mut trial.meter),
        "trunc-caps",
    );
    fs::write(trial.cold.join("capsules.bin"), &capsules).unwrap();
    refused.push("truncated capsules");

    let mut omission = trial.root.clone();
    let (osi, page_index, disk, mut page, page_original) = (0..SHARDS)
        .find_map(|si| {
            page_with_entries(trial, si).map(|(pi, disk, page, raw)| (si, pi, disk, page, raw))
        })
        .unwrap();
    page.entries.pop();
    let encoded = page.encode().unwrap();
    fs::write(page_path(trial.cold, osi, disk), encoded).unwrap();
    omission.shards[osi].pages[page_index].digest = digest(&encoded);
    err(
        install::validate_files(&omission, trial.cold, ordered, &mut trial.meter),
        "omitted",
    );
    fs::write(page_path(trial.cold, osi, disk), page_original).unwrap();
    refused.push("resealed omission");

    let hot_pages = trial.root.shards[HOT].pages.len();
    assert!(hot_pages > 1);
    let mut items = Vec::new();
    for (pi, desc) in trial.root.shards[HOT].pages.iter().enumerate() {
        let raw = fs::read(page_path(trial.cold, HOT, desc.page)).unwrap();
        let page = Page::decode(raw.as_slice().try_into().unwrap()).unwrap();
        for (name, _) in page.entries {
            items.push((name.to_vec(), ((pi + 1) % hot_pages) as u8));
        }
    }
    let wrong = Map::build(&items, hot_pages as u8).unwrap();
    let mut bad_label = trial.root.clone();
    bad_label.shards[HOT].map = wrong.encode();
    err(
        install::validate_files(&bad_label, trial.cold, ordered, &mut trial.meter),
        "dup or wrong label",
    );
    refused.push("wrong label");

    let mut rival = trial.root.clone();
    rival.shards[HOT].pages[0].digest[0] ^= 1;
    err(
        install::check_transition(split_before, &rival),
        "off-path change",
    );
    refused.push("off-path change");
    err(
        install::validate_files(
            &trial.root,
            trial.cold,
            &ordered[..ordered.len() - 1],
            &mut trial.meter,
        ),
        "root cut",
    );
    refused.push("stale cut");

    let pending = home.resolve(&trial.gate, false, "rq/0036", &mut trial.meter)?;
    trial.gate.permit(false)?;
    err(
        home.resolve(&trial.gate, false, "rq/0036", &mut trial.meter),
        "stale-root",
    );
    trial.gate.permit(true)?;
    err(home.finish(&trial.gate, pending, None), "stale");
    let fresh = home.resolve(&trial.gate, false, "rq/0036", &mut trial.meter)?;
    assert!(home.finish(&trial.gate, fresh, None)?.is_some());
    refused.push("revocation/regrant");
    Ok(Negative {
        fault_refusals: refused,
    })
}
