use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use qoredb::VersionId;
use qoredb::handoff::branches::{Delivery, Document, Edit, Point, Select, View};
use qoredb::quorum::{Answer, Config, Leader, Mode, Network, Read, Transaction, Verdict};
use qoredb_reference::{checked, local::Local, view};
use sha2::{Digest, Sha256};

use super::{
    ACTOR, BRANCH, CHOICE_BYTES, Copies, FEED_LIMIT, FEED_PAGES_LIMIT, HALF, KEYS, PREFIX_BYTES,
    PREFIX_IDS, PREFIX_SLOT, Snapshot, TARGET_KEY,
};

pub(super) fn pad(text: &str, bytes: usize) -> Result<String, String> {
    if text.len() > bytes {
        return Err(format!("payload text {} exceeds {bytes} bytes", text.len()));
    }
    let mut out = String::with_capacity(bytes);
    out.push_str(text);
    out.extend(std::iter::repeat_n('.', bytes - text.len()));
    Ok(out)
}

pub(super) fn declared_payloads() -> Result<(String, String), String> {
    let first = pad("choice-declared-shared-first-half-", HALF)?;
    let a_tail = pad("choice-declared-alternative-A-tail-", HALF)?;
    let b_tail = pad("choice-declared-alternative-B-tail-", HALF)?;
    let a = format!("{first}{a_tail}");
    let b = format!("{first}{b_tail}");
    if a.len() != CHOICE_BYTES
        || b.len() != CHOICE_BYTES
        || a == b
        || a[..HALF] != b[..HALF]
        || a[HALF..] == b[HALF..]
    {
        return Err("declared alternatives have the wrong size or halves".into());
    }
    Ok((a, b))
}

pub(super) fn changed_body(payload: &str) -> Result<String, String> {
    let mut bytes = payload.as_bytes().to_vec();
    let last = bytes.last_mut().ok_or("empty choice body")?;
    *last = if *last == b'z' { b'y' } else { b'z' };
    let changed = String::from_utf8(bytes).map_err(|e| e.to_string())?;
    if changed == payload || changed.len() != payload.len() {
        return Err("changed body did not preserve size or difference".into());
    }
    Ok(changed)
}

pub(super) fn unseen_payload(
    point: &Point,
    declared_a: &str,
    declared_b: &str,
    external_bit: bool,
) -> Result<String, String> {
    let doc = point
        .document
        .as_ref()
        .ok_or("pinned read observed no document")?;
    let seed = format!(
        "unseen-after-read:bit{}:b{}:c{}:k{}:v{}:o{}:t{}",
        u8::from(external_bit),
        point.view.branch,
        point.view.cut.through,
        point.key,
        doc.id.transaction,
        doc.id.ordinal,
        doc.time
    );
    let first = pad(&seed, HALF)?;
    let out = format!("{first}{}", &declared_b[HALF..]);
    if out.len() != CHOICE_BYTES
        || out == declared_a
        || out == declared_b
        || out[..HALF] == declared_a[..HALF]
        || out[HALF..] != declared_b[HALF..]
    {
        return Err("unseen write did not remain distinct with a shared half".into());
    }
    Ok(out)
}

pub(super) fn next_mask(mask: u8) -> Result<u8, String> {
    match mask {
        1 => Ok(2),
        2 => Ok(4),
        4 => Ok(1),
        _ => Err(format!("invalid voter mask {mask}")),
    }
}

pub(super) fn begin_write<N: Network>(
    leader: &Leader<N>,
    id: u64,
    key: u8,
    time: i64,
    payload: &str,
    insert: bool,
) -> Result<Transaction, String> {
    let mut ticket = checked(leader.begin(ACTOR, BRANCH, id))?;
    if insert {
        checked(ticket.insert(key, time, payload))?;
    } else {
        checked(ticket.put(key, time, payload))?;
    }
    Ok(ticket)
}

fn clone_file(from: &File, to: &File) -> Result<bool, String> {
    #[cfg(not(any(target_arch = "sparc", target_arch = "sparc64")))]
    match rustix::fs::ioctl_ficlone(to, from) {
        Ok(()) => return Ok(true),
        Err(
            rustix::io::Errno::OPNOTSUPP
            | rustix::io::Errno::NOTTY
            | rustix::io::Errno::XDEV
            | rustix::io::Errno::INVAL
            | rustix::io::Errno::NOSYS
            | rustix::io::Errno::PERM,
        ) => {}
        Err(e) => return Err(format!("reflink failed: {e}")),
    }
    Ok(false)
}

fn copy_file(src: &Path, dst: &Path, stats: &mut Copies) -> Result<(), String> {
    let mut from = File::open(src).map_err(|e| format!("open {}: {e}", src.display()))?;
    let mut to = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dst)
        .map_err(|e| format!("create {}: {e}", dst.display()))?;
    let cloned = clone_file(&from, &to)?;
    if !cloned {
        io::copy(&mut from, &mut to).map_err(|e| e.to_string())?;
    }
    to.sync_all().map_err(|e| e.to_string())?;
    drop(to);
    let original = fs::read(src).map_err(|e| e.to_string())?;
    let duplicate = fs::read(dst).map_err(|e| e.to_string())?;
    if original != duplicate {
        return Err(format!("prefix copy differs: {}", dst.display()));
    }
    stats.files += 1;
    if cloned {
        stats.reflink += 1;
    } else {
        stats.fallback += 1;
    }
    Ok(())
}

pub(super) fn copy_tree(src: &Path, dst: &Path, stats: &mut Copies) -> Result<(), String> {
    fs::create_dir(dst).map_err(|e| e.to_string())?;
    let mut entries: Vec<_> = fs::read_dir(src)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let ty = entry.file_type().map_err(|e| e.to_string())?;
        let to = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_tree(&entry.path(), &to, stats)?;
        } else if ty.is_file() {
            copy_file(&entry.path(), &to, stats)?;
        } else {
            return Err("non-file entry in prefix store".into());
        }
    }
    Ok(())
}

fn freeze_files(root: &Path) -> Result<(), String> {
    let mut entries: Vec<_> = fs::read_dir(root)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            freeze_files(&path)?;
        } else {
            fs::set_permissions(&path, fs::Permissions::from_mode(0o400))
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn collect_files(dir: &Path, rel: &Path, files: &mut Vec<(String, Vec<u8>)>) -> Result<(), String> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let next = rel.join(entry.file_name());
        if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            collect_files(&entry.path(), &next, files)?;
        } else if entry.file_type().map_err(|e| e.to_string())?.is_file() {
            let bytes = fs::read(entry.path()).map_err(|e| e.to_string())?;
            files.push((next.to_string_lossy().into_owned(), bytes));
        } else {
            return Err("unexpected prefix entry".into());
        }
    }
    Ok(())
}

pub(super) fn tree_digest(root: &Path) -> Result<[u8; 32], String> {
    let mut files = Vec::new();
    collect_files(root, Path::new(""), &mut files)?;
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let mut hash = Sha256::new();
    for (path, bytes) in files {
        hash.update(path.as_bytes());
        hash.update([0]);
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(&bytes);
    }
    Ok(hash.finalize().into())
}

pub(super) fn feed_pages<N: Network>(
    leader: &Leader<N>,
    want_pages: usize,
) -> Result<Vec<Delivery>, String> {
    let current = view(leader, ACTOR, BRANCH, None)?;
    let mut cursor = None;
    let mut items = Vec::new();
    let mut pages = 0usize;
    loop {
        let Answer::Feed(page) = checked(leader.read(
            ACTOR,
            Read::Feed(current.clone(), cursor.take(), FEED_LIMIT),
        ))?
        else {
            return Err("feed returned another answer".into());
        };
        if page.view != current || page.query.is_some() || page.items.len() > FEED_LIMIT {
            return Err("feed page changed view, query or limit".into());
        }
        pages += 1;
        if pages > FEED_PAGES_LIMIT {
            return Err("feed did not terminate".into());
        }
        items.extend(page.items);
        match page.next {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }
    if pages != want_pages {
        return Err(format!("feed used {pages} pages, expected {want_pages}"));
    }
    Ok(items)
}

pub(super) fn old_feed<N: Network>(
    leader: &Leader<N>,
    pinned: &View,
) -> Result<Vec<Delivery>, String> {
    let Answer::Feed(page) =
        checked(leader.read(ACTOR, Read::Feed(pinned.clone(), None, FEED_LIMIT)))?
    else {
        return Err("old-view feed returned another answer".into());
    };
    if page.view != *pinned
        || page.query.is_some()
        || page.next.is_some()
        || page.items.len() > FEED_LIMIT
    {
        return Err("old-view feed changed view, query, limit or coverage".into());
    }
    Ok(page.items)
}

pub(super) fn check_prefix_reply<N: Network>(
    leader: &Leader<N>,
    snapshot: &Snapshot,
) -> Result<Point, String> {
    let pinned = view(leader, ACTOR, BRANCH, Some(PREFIX_SLOT))?;
    if pinned != snapshot.view {
        return Err(format!("pinned view changed: {pinned:?}"));
    }
    let Answer::Point(point) = checked(leader.read(
        ACTOR,
        Read::Point(pinned.clone(), TARGET_KEY, Select::Latest),
    ))?
    else {
        return Err("pinned read returned another answer".into());
    };
    if point != snapshot.point {
        return Err(format!(
            "pinned full point reply changed: {point:?} != {:?}",
            snapshot.point
        ));
    }
    Ok(point)
}

pub(super) fn build_prefix(root: &Path) -> Result<Snapshot, String> {
    let mut local = Local::create(root, [10, 20, 30])?;
    let payloads = [
        (
            KEYS[0],
            1,
            pad("prefix-store-alpha-", PREFIX_BYTES)?,
            PREFIX_IDS[0],
        ),
        (
            KEYS[1],
            2,
            pad("prefix-store-beta-", PREFIX_BYTES)?,
            PREFIX_IDS[1],
        ),
        (
            TARGET_KEY,
            7,
            pad("prefix-store-target-", PREFIX_BYTES)?,
            PREFIX_IDS[2],
        ),
    ];
    let mut want_feed = Vec::new();
    let mut prefix_doc = None;
    for (slot, (key, time, payload, id)) in payloads.iter().enumerate() {
        let position = slot as u64 + 1;
        let tx = begin_write(local.service(), *id, *key, *time, payload, true)?;
        let batch = checked(
            local
                .service_mut()
                .certify(Mode::Ordered, std::slice::from_ref(&tx)),
        )?;
        let decision = batch
            .outcomes
            .first()
            .ok_or("prefix batch had no outcome")?;
        if batch.outcomes.len() != 1
            || batch.reused != [false]
            || decision.verdict != Verdict::Committed
            || decision.receipt.sequence != position
            || decision.receipt.events != 1
            || local.head().slot != position
        {
            return Err(format!("prefix slot {position} outcome changed: {batch:?}"));
        }
        let doc = Document {
            key: *key,
            id: VersionId {
                transaction: position,
                ordinal: 0,
            },
            previous: None,
            time: *time,
            edit: Edit::Put(payload.clone()),
        };
        if *key == TARGET_KEY {
            prefix_doc = Some(doc.clone());
        }
        want_feed.push(Delivery {
            branch: BRANCH,
            position,
            request: *id,
            changes: vec![doc],
        });
    }
    let prefix_doc = prefix_doc.ok_or("prefix never wrote the target key")?;
    let config: Config = local.config();
    let head = local.head().clone();
    let view_pin = view(local.service(), ACTOR, BRANCH, Some(PREFIX_SLOT))?;
    let Answer::Point(point) = checked(local.service().read(
        ACTOR,
        Read::Point(view_pin.clone(), TARGET_KEY, Select::Latest),
    ))?
    else {
        return Err("prefix read returned another answer".into());
    };
    if point.view != view_pin
        || point.key != TARGET_KEY
        || point.select != Select::Latest
        || point.document.as_ref() != Some(&prefix_doc)
    {
        return Err(format!("prefix pinned reply changed: {point:?}"));
    }
    let got_feed = feed_pages(local.service(), 1)?;
    if got_feed != want_feed {
        return Err(format!("prefix feed {got_feed:?} != {want_feed:?}"));
    }
    drop(local);
    freeze_files(root)?;
    let template_digest = tree_digest(root)?;
    Ok(Snapshot {
        config,
        head,
        view: view_pin,
        point,
        feed: want_feed,
        prefix_doc,
        template_digest,
    })
}

pub(super) fn revoked_feed(snapshot: &Snapshot) -> Vec<Delivery> {
    let mut feed = snapshot.feed.clone();
    for delivery in &mut feed {
        for change in &mut delivery.changes {
            if change.key == TARGET_KEY {
                change.edit = Edit::Denied;
            }
        }
    }
    feed
}

pub(super) fn check_historical_denied<N: Network>(
    leader: &Leader<N>,
    snapshot: &Snapshot,
    policy: u64,
) -> Result<(), String> {
    let historical = view(leader, ACTOR, BRANCH, Some(PREFIX_SLOT))?;
    if historical.cut.through != PREFIX_SLOT || historical.policy != policy {
        return Err(format!("historical view changed: {historical:?}"));
    }
    let Answer::Point(point) =
        checked(leader.read(ACTOR, Read::Point(historical, TARGET_KEY, Select::Latest)))?
    else {
        return Err("historical read returned another answer".into());
    };
    let doc = point.document.ok_or("historical target vanished")?;
    if doc.id != snapshot.prefix_doc.id
        || doc.time != snapshot.prefix_doc.time
        || doc.edit != Edit::Denied
    {
        return Err(format!(
            "revocation published or changed the target: {doc:?}"
        ));
    }
    Ok(())
}
