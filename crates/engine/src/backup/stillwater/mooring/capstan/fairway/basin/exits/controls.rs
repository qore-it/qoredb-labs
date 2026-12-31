use super::setup::{check_no_slots, first_tip, private_dir, publish_group, seed_base};
use super::*;
use crate::backup::{BackupOptions, verify};
use crate::{Result, Store};
use std::fs;
use std::path::Path;

const MAGIC: &[u8] = b"Basin01\n";
const CHECK: usize = 64;

pub(super) struct Refusals {
    pub damaged: u64,
    pub missing: u64,
    pub disconnected: u64,
    pub stale: u64,
    pub concurrent: u64,
    pub wrong_anchor: u64,
    pub ninth: u64,
    pub failed_publication: u64,
    pub primaries_removed: u64,
    pub unchanged: bool,
}

fn rehash(raw: &mut [u8]) -> Result<()> {
    let end = raw.len().checked_sub(CHECK).ok_or(BAD)?;
    let hash = digest(&raw[..end]);
    ensure(hash.len() == CHECK, BAD)?;
    raw[end..].copy_from_slice(hash.as_bytes());
    Ok(())
}

fn mutate_header_base(raw: &mut [u8], from: &str, to: &str) -> Result<()> {
    ensure(raw.starts_with(MAGIC) && from.len() == to.len(), BAD)?;
    let len = u32::from_le_bytes(raw[MAGIC.len()..MAGIC.len() + 4].try_into().unwrap()) as usize;
    let start = MAGIC.len() + 4;
    let end = start.checked_add(len).ok_or(BAD)?;
    let header = std::str::from_utf8(&raw[start..end]).map_err(|_| BAD)?;
    let changed = header.replace(from, to);
    ensure(changed != header && changed.len() == len, BAD)?;
    raw[start..end].copy_from_slice(changed.as_bytes());
    Ok(())
}

fn damage_controls(root: &Path, base: &Report) -> Result<(u64, u64, u64, u64)> {
    let pub_dir = root.join("basin");
    private_dir(&pub_dir)?;
    let source = root.join("source");
    let mut db = Store::open(&source, CACHE)?;
    let old = db.pin(Some(base.store.head - 1))?;
    let first = first_tip(&base.sha256);
    let mut publisher = Publisher::create(&pub_dir, first.clone())?;
    let latest = pub_dir.join("selection/latest");
    let mut replies = vec![];
    let mut prior = first.clone();
    publish_group(
        &mut db,
        old,
        &mut publisher,
        &mut prior,
        &mut replies,
        0,
        &[1, 2],
    )?;
    let old2 = fs::read(&latest)?;
    publish_group(
        &mut db,
        old,
        &mut publisher,
        &mut prior,
        &mut replies,
        0,
        &[3, 4],
    )?;
    let valid4 = fs::read(&latest)?;
    let stale_dir = root.join("stale-index");
    private_dir(&stale_dir)?;
    let mut stale_index = Overlay::new(&stale_dir, first.clone())?;
    let w4 = Window::read(&pub_dir)?;
    ensure(w4.selected.tip.n == 4 && w4.images.len() == 4, BAD)?;
    ensure(
        w4.apply(&mut stale_index)? == 4 && stale_index.cursor.n == 4,
        BAD,
    )?;

    fs::write(&latest, &old2)?;
    let w2 = Window::read(&pub_dir)?;
    ensure(w2.selected.tip.n == 2, BAD)?;
    ensure(w2.apply(&mut stale_index).is_err(), BAD)?;
    ensure(stale_index.cursor.n == 4, BAD)?;
    let stale = 1;
    fs::write(&latest, &valid4)?;

    publish_group(
        &mut db,
        old,
        &mut publisher,
        &mut prior,
        &mut replies,
        4,
        &[5],
    )?;
    let slice5 = fs::read(&latest)?;
    let w5 = Window::read(&pub_dir)?;
    ensure(w5.selected.tip.n == 5 && w5.images.len() == 1, BAD)?;
    let disc_dir = root.join("disconnected-index");
    private_dir(&disc_dir)?;
    let mut disc = Overlay::new(&disc_dir, first.clone())?;
    ensure(w5.apply(&mut disc).is_err(), BAD)?;
    ensure(disc.cursor.n == 0, BAD)?;
    let disconnected = 1;

    drop(publisher);
    drop(db);
    fs::remove_dir_all(&source)?;
    ensure(!source.exists(), BAD)?;

    let foreign_base = digest(b"basin-exit-foreign-anchor");
    ensure(foreign_base != base.sha256, BAD)?;
    let foreign = Tip {
        base: foreign_base.clone(),
        n: 0,
        hash: foreign_base.clone(),
    };
    let foreign_dir = root.join("foreign-index");
    private_dir(&foreign_dir)?;
    let foreign_index = Overlay::new(&foreign_dir, foreign.clone())?;
    fs::write(&latest, &valid4)?;
    let valid_w = Window::read(&pub_dir)?;
    ensure(valid_w.selected.tip.n == 4, BAD)?;
    let mut foreign_index = foreign_index;
    ensure(valid_w.apply(&mut foreign_index).is_err(), BAD)?;
    ensure(foreign_index.cursor == foreign, BAD)?;
    fs::write(&latest, &slice5)?;

    let mut damaged = 0;
    fs::write(&latest, &slice5[..slice5.len() - 1])?;
    ensure(Window::read(&pub_dir).is_err(), BAD)?;
    damaged += 1;
    fs::write(&latest, b"not-a-basin-window")?;
    ensure(Window::read(&pub_dir).is_err(), BAD)?;
    damaged += 1;
    let mut body_bad = valid4.clone();
    let at = body_bad.len().checked_sub(CHECK + 1).ok_or(BAD)?;
    body_bad[at] ^= 1;
    rehash(&mut body_bad)?;
    fs::write(&latest, &body_bad)?;
    ensure(Window::read(&pub_dir).is_err(), BAD)?;
    damaged += 1;
    let mut anchor_bad = valid4.clone();
    mutate_header_base(&mut anchor_bad, &base.sha256, &foreign_base)?;
    rehash(&mut anchor_bad)?;
    fs::write(&latest, &anchor_bad)?;
    ensure(Window::read(&pub_dir).is_err(), BAD)?;
    damaged += 1;
    fs::remove_file(&latest)?;
    ensure(Window::read(&pub_dir).is_err(), BAD)?;
    let missing = 1;
    fs::write(&latest, &slice5)?;

    let restored = Window::read(&pub_dir)?;
    ensure(restored.selected.tip.n == 5, BAD)?;
    ensure(restored.apply(&mut stale_index)? == 1, BAD)?;
    ensure(stale_index.cursor.n == 5, BAD)?;
    ensure(
        verify(&root.join("protected"), BackupOptions::default())? == *base,
        BAD,
    )?;
    Ok((damaged, missing, disconnected, stale))
}

fn ninth_controls(root: &Path, base: &Report) -> Result<(u64, u64, u64)> {
    let pub_dir = root.join("basin");
    private_dir(&pub_dir)?;
    let source = root.join("source");
    let mut db = Store::open(&source, CACHE)?;
    let old = db.pin(Some(base.store.head - 1))?;
    let first = first_tip(&base.sha256);
    let mut publisher = Publisher::create(&pub_dir, first.clone())?;
    let latest = pub_dir.join("selection/latest");
    let mut replies = vec![];
    let mut prior = first.clone();
    for group in [&[1u64, 2][..], &[3, 4], &[5], &[6, 7], &[8]] {
        publish_group(
            &mut db,
            old,
            &mut publisher,
            &mut prior,
            &mut replies,
            0,
            group,
        )?;
    }
    let bytes8 = fs::read(&latest)?;
    let window = Window::read(&pub_dir)?;
    ensure(window.selected.tip.n == 8 && window.images.len() == 8, BAD)?;
    ensure(super::super::room(prior.n, 0, 1).is_err(), BAD)?;
    ensure(db.outcome("mooring/9")?.is_none(), BAD)?;
    // The second guard rejects the count before inspecting another image.
    let result = publisher.publish(0, &window.images[..1], None, &mut Phases::default(), |_| {});
    ensure(matches!(result, Err(crate::Error::Limit(_))), BAD)?;
    ensure(fs::read(&latest)? == bytes8, BAD)?;
    let ninth = 1;
    let failed_publication = 1;
    drop(publisher);
    drop(db);
    fs::remove_dir_all(&source)?;
    ensure(!source.exists(), BAD)?;
    let window = Window::read(&pub_dir)?;
    ensure(window.selected.tip.n == 8 && window.images.len() == 8, BAD)?;
    let verify_dir = root.join("verify-index");
    private_dir(&verify_dir)?;
    let mut index = Overlay::new(&verify_dir, first)?;
    ensure(window.apply(&mut index)? == 8 && index.cursor.n == 8, BAD)?;
    ensure(
        verify(&root.join("protected"), BackupOptions::default())? == *base,
        BAD,
    )?;
    Ok((ninth, failed_publication, 1))
}

fn concurrent_control(root: &Path) -> Result<u64> {
    let base = digest(b"basin-exit-concurrent-anchor");
    let first = Tip {
        base: base.clone(),
        n: 0,
        hash: base,
    };
    let first_writer = Publisher::create(root, first.clone())?;
    ensure(Publisher::create(root, first.clone()).is_err(), BAD)?;
    ensure(Window::read(root)?.selected.tip == first, BAD)?;
    drop(first_writer);
    let concurrent = 1;
    Ok(concurrent)
}

pub(super) fn run(root: &Path) -> Result<Refusals> {
    let a = root.join("controls-a");
    create_private_root(&a)?;
    let base_a = seed_base(&a)?;
    let (damaged, missing, disconnected, stale) = damage_controls(&a, &base_a)?;
    let primaries_a = 1;

    let b = root.join("controls-b");
    create_private_root(&b)?;
    let base_b = seed_base(&b)?;
    let (ninth, failed_publication, primaries_b) = ninth_controls(&b, &base_b)?;

    let c = root.join("controls-concurrent");
    create_private_root(&c)?;
    let concurrent = concurrent_control(&c)?;

    ensure(
        check_no_slots(&a)? == 0 && check_no_slots(&b)? == 0 && check_no_slots(&c)? == 0,
        BAD,
    )?;
    ensure(
        verify(&a.join("protected"), BackupOptions::default())? == base_a
            && verify(&b.join("protected"), BackupOptions::default())? == base_b
            && !a.join("source").exists()
            && !b.join("source").exists(),
        BAD,
    )?;
    let wrong_anchor = 1;
    Ok(Refusals {
        damaged,
        missing,
        disconnected,
        stale,
        concurrent,
        wrong_anchor,
        ninth,
        failed_publication,
        primaries_removed: primaries_a + primaries_b,
        unchanged: true,
    })
}
