use super::super::tests::{history, pin};
use super::*;
mod custody;
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::inotify::{self, CreateFlags, WatchFlags},
};
use std::{fs, io::Write, os::unix::fs::PermissionsExt, sync::mpsc, thread};

fn mode(p: &Path, bits: u32) {
    fs::set_permissions(p, fs::Permissions::from_mode(bits)).unwrap();
}

// Parallel crash tests can fork while a fixture writer is open.
pub(super) fn close_writer(path: &Path, writer: fs::File) {
    let fd = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK).unwrap();
    inotify::add_watch(&fd, path, WatchFlags::CLOSE_WRITE).unwrap();
    let mut ready = [PollFd::new(&fd, PollFlags::IN)];
    drop(writer);
    let limit = Timespec {
        tv_sec: 10,
        tv_nsec: 0,
    };
    assert_eq!(poll(&mut ready, Some(&limit)).unwrap(), 1);
    assert_eq!(ready[0].revents(), PollFlags::IN);
}

pub(super) fn sealed(path: &Path, bytes: &[u8]) {
    let mut writer = fs::File::create_new(path).unwrap();
    writer.write_all(bytes).unwrap();
    mode(path, 0o400);
    close_writer(path, writer);
}

pub(super) fn files() -> (tempfile::TempDir, String) {
    let (tmp, digest) = chain::tests::archives_with(history(), sealed);
    for i in 0..2 {
        mode(&tmp.path().join(i.to_string()), 0o700);
    }
    mode(tmp.path(), 0o700);
    (tmp, digest)
}

#[test]
fn a_late_writer_close_alone_trips_the_new_observer() {
    let (tmp, _) = files();
    let path = tmp.path().join("1/0.pack");
    mode(&path, 0o600);
    let writer = fs::OpenOptions::new().write(true).open(&path).unwrap();
    let inherited = writer.try_clone().unwrap();
    drop(writer);
    mode(&path, 0o400);
    let alarm = Alarm::arm(tmp.path(), &[0, 0], false).unwrap();
    close_writer(&path, inherited);
    assert!(matches!(alarm.check(), Err(Failure::Stale)));
}

fn absent(owner: &Owner, grant: &Grant) -> Result<bool> {
    Ok(owner
        .point(grant, 99, 3072, Select::Latest, Access::Sector)?
        .selection
        .document
        .is_none())
}

#[test]
fn a_nonwinner_mutation_between_check_and_response_revokes_the_answer() {
    let (tmp, digest) = files();
    let p = tmp.path().join("0/4.pack");
    for change in 0..4 {
        let (owner, grant) = pin(&digest).bind(tmp.path(), &[0, 0], true, false).unwrap();
        assert!(absent(&owner, &grant).unwrap());
        let result = owner.bracket(&grant, |reader| {
            let pending = reader.resolve(99, 3072, Select::Latest, Access::Sector)?;
            assert!(pending.selection.document.is_none());
            match change {
                0 => {
                    mode(&p, 0o600);
                    mode(&p, 0o400);
                }
                1 => {
                    let b = tmp.path().join("0/b");
                    fs::rename(&p, &b).unwrap();
                    fs::rename(b, &p).unwrap();
                }
                2 => {
                    let b = tmp.path().join("alias");
                    fs::hard_link(&p, &b).unwrap();
                    fs::remove_file(b).unwrap();
                }
                _ => {
                    let b = tmp.path().join("1/0.keys");
                    let raw = fs::read(&b).unwrap();
                    fs::remove_file(&b).unwrap();
                    sealed(&b, &raw);
                }
            }
            Ok(pending)
        });
        assert!(result.is_err());
        assert!(absent(&owner, &grant).is_err());
        assert!(owner.withdraw(&grant, 0).is_err());
    }
}

#[test]
fn replacement_is_fenced_and_never_restores_old_permissions() {
    let (tmp, digest) = files();
    let selected = pin(&digest);
    for masks in [[0, 0], [3, 12], [17, 6]] {
        let (owner, mut grant) = selected.bind(tmp.path(), &masks, true, false).unwrap();
        let watches = 16 - masks.iter().map(|v| v.count_ones() as usize).sum::<usize>();
        assert_eq!(owner.watches().unwrap(), watches);
        assert!(owner.withdraw(&grant, 2).is_err());
        for i in [0, 1, 0] {
            let switch = owner.withdraw(&grant, i).unwrap();
            assert!(owner.withdraw(&grant, i).is_err());
            assert!(absent(&owner, &grant).is_err());
            let dir = tmp.path().join(i.to_string());
            let role = masks[i].trailing_ones();
            let file = dir.join(format!("{role}.pack"));
            let pending = dir.join("pending");
            sealed(&pending, &fs::read(&file).unwrap());
            fs::rename(pending, &file).unwrap();
            let renewal = owner.renew(switch).unwrap();
            let size = |ext: &str| {
                fs::metadata(dir.join(format!("{role}.{ext}")))
                    .unwrap()
                    .len()
            };
            assert_eq!(
                renewal.checked_bytes,
                size("keys") + size("root") + size("pack") * (5 - u64::from(masks[i].count_ones()))
            );
            assert!(absent(&owner, &grant).is_err());
            grant = renewal.grant;
            assert!(absent(&owner, &grant).unwrap());
            let d = owner
                .point(&grant, 0, 1608, Select::Effective(19), Access::Page)
                .unwrap();
            assert_eq!(d.selection.document.unwrap().id.transaction, 1513);
            let latest = owner
                .point(&grant, 0, 1537, Select::Latest, Access::Sector)
                .unwrap()
                .selection
                .document
                .unwrap();
            assert_eq!(latest.id.transaction, 1537);
            assert_eq!(latest.previous.unwrap().transaction, 1513);
        }
        owner.retire().unwrap();
        assert!(absent(&owner, &grant).is_err());
        let (fresh, other) = selected.bind(tmp.path(), &masks, true, false).unwrap();
        assert!(absent(&fresh, &grant).is_err());
        assert!(absent(&fresh, &other).unwrap());
    }
}

#[test]
fn unchanged_files_cannot_distinguish_a_revocation() {
    let (tmp, digest) = files();
    let selected = pin(&digest);
    let (owner, original) = selected.bind(tmp.path(), &[0, 0], true, false).unwrap();
    let next = owner.rotate(&original).unwrap();
    // No notification was necessary. Even a clean alarm cannot restore the old grant.
    owner
        .read()
        .unwrap()
        .as_ref()
        .unwrap()
        .alarm
        .check()
        .unwrap();
    assert!(matches!(absent(&owner, &original), Err(Failure::Stale)));
    assert!(owner.rotate(&original).is_err());
    assert!(owner.withdraw(&original, 1).is_err());
    assert!(absent(&owner, &next).unwrap());
    let switch = owner.withdraw(&next, 0).unwrap();
    let next = owner.renew(switch).unwrap().grant;
    mode(&tmp.path().join("0/4.pack"), 0o600);
    assert!(matches!(absent(&owner, &next), Err(Failure::Stale)));
}

#[test]
fn missing_observer_or_changed_sibling_is_not_an_empty_result() {
    for change in 0..4 {
        let (tmp, digest) = files();
        let (owner, grant) = pin(&digest)
            .bind(tmp.path(), &[0, 0], false, false)
            .unwrap();
        if change == 0 {
            owner
                .read()
                .unwrap()
                .as_ref()
                .unwrap()
                .alarm
                .lose_watch()
                .unwrap();
        } else {
            let switch = owner.withdraw(&grant, 1).unwrap();
            let p = tmp.path().join(match change {
                1 => "0/0.pack",
                2 => "1/4.pack",
                _ => "1/0.root",
            });
            mode(&p, 0o600);
            if change != 1 {
                let mut raw = fs::read(&p).unwrap();
                raw[0] ^= 1;
                fs::write(&p, raw).unwrap();
            }
            mode(&p, 0o400);
            assert!(owner.renew(switch).is_err());
        }
        assert!(absent(&owner, &grant).is_err());
    }
}

#[test]
fn a_writer_cannot_cross_a_reader_critical_section() {
    let (tmp, digest) = files();
    let (owner, grant) = pin(&digest).bind(tmp.path(), &[0, 0], true, false).unwrap();
    let (tx, rx) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    thread::scope(|scope| {
        let o = &owner;
        let g = &grant;
        let t = scope.spawn(move || {
            o.bracket(g, |reader| {
                tx.send(()).unwrap();
                wait.recv_timeout(std::time::Duration::from_secs(10))
                    .unwrap();
                reader.resolve(99, 3000, Select::Latest, Access::Sector)
            })
        });
        rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        assert!(owner.state.try_write().is_err());
        release.send(()).unwrap();
        let switch = owner.withdraw(&grant, 0).unwrap();
        assert!(t.join().unwrap().unwrap().selection.document.is_none());
        assert!(absent(&owner, &grant).is_err());
        owner.retire().unwrap();
        assert!(owner.renew(switch).is_err());
    });
}

#[test]
fn stale_switch_and_writable_admission_are_rejected() {
    let (tmp, digest) = files();
    let selected = pin(&digest);
    let (a, t) = selected.bind(tmp.path(), &[0, 0], true, false).unwrap();
    let old = a.withdraw(&t, 0).unwrap();
    drop(a);
    let (b, g) = selected.bind(tmp.path(), &[0, 0], true, false).unwrap();
    let fresh = b.withdraw(&g, 0).unwrap();
    assert!(b.renew(old).is_err());
    let path = tmp.path().join("0/0.keys");
    mode(&path, 0o600);
    assert!(b.renew(fresh).is_err());
    assert!(selected.bind(tmp.path(), &[0, 0], true, false).is_err());
}
