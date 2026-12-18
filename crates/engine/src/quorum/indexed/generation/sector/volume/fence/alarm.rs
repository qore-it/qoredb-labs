//! Local tripwire. The owner write fence, not notification delivery, orders changes.
use super::*;
use rustix::{
    event::{PollFd, PollFlags, Timespec, epoll, poll},
    fd::OwnedFd,
    fs::inotify::{self, CreateFlags, WatchFlags},
};
use std::{fs, os::unix::fs::MetadataExt, path::PathBuf};

#[derive(Eq, PartialEq)]
struct Root(u64, u64, u32, i64, i64);

impl Root {
    fn read(dir: &Path) -> Result<Self> {
        let m = fs::symlink_metadata(dir).map_err(|_| Failure::Unavailable)?;
        require(m.is_dir() && m.mode() & 0o022 == 0)?;
        Ok(Self(m.dev(), m.ino(), m.mode(), m.ctime(), m.ctime_nsec()))
    }
}

pub(super) struct Watch {
    id: Arc<()>,
    fd: OwnedFd,
    count: usize,
    #[cfg(test)]
    directory: i32,
}

impl Watch {
    fn arm(dir: &Path, mask: u8, device: u64, changing: Option<usize>) -> Result<Self> {
        require(mask.count_ones() <= 2 && mask >> 5 == 0)?;
        let copy = mask.trailing_ones();
        let mut names = vec![format!("{copy}.root"), format!("{copy}.keys")];
        for i in 0..K + 2 {
            if mask & (1 << i) == 0 && Some(i) != changing {
                names.push(format!("{i}.pack"));
            }
        }
        Self::observe(device, changing.is_none(), vec![(dir.to_owned(), names)])
    }

    fn observe(device: u64, stable: bool, paths: Vec<(PathBuf, Vec<String>)>) -> Result<Self> {
        let fd = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK)
            .map_err(|_| Failure::Unavailable)?;
        let flags = WatchFlags::DONT_FOLLOW
            | WatchFlags::MASK_CREATE
            | WatchFlags::ATTRIB
            | WatchFlags::CLOSE_WRITE
            | WatchFlags::MODIFY
            | WatchFlags::DELETE_SELF
            | WatchFlags::MOVE_SELF;
        let mut namespace = flags | WatchFlags::ONLYDIR;
        if stable {
            namespace |= WatchFlags::CREATE | WatchFlags::DELETE | WatchFlags::MOVE;
        }
        let mut ids = BTreeSet::new();
        for (dir, names) in paths {
            let entry = Root::read(&dir)?;
            require(entry.0 == device)?;
            let wd = inotify::add_watch(&fd, &dir, namespace).map_err(|_| Failure::Unavailable)?;
            require(ids.insert(wd))?;
            for name in names {
                let path = dir.join(name);
                let watch =
                    inotify::add_watch(&fd, &path, flags).map_err(|_| Failure::Unavailable)?;
                let m = fs::symlink_metadata(&path).map_err(|_| Failure::Unavailable)?;
                require(
                    ids.insert(watch)
                        && m.dev() == device
                        && m.is_file()
                        && m.nlink() == 1
                        && m.mode() & 0o222 == 0,
                )?;
            }
            require(Root::read(&dir)? == entry)?;
        }
        require(!ids.is_empty())?;
        Ok(Self {
            id: Arc::new(()),
            fd,
            count: ids.len(),
            #[cfg(test)]
            directory: *ids.first().ok_or(Failure::Invalid)?,
        })
    }

    pub(super) fn check(&self) -> Result<()> {
        quiet(&self.fd)
    }
}

fn quiet(events: &OwnedFd) -> Result<()> {
    let mut fd = [PollFd::new(events, PollFlags::IN)];
    let wait = Timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // Never drain a queue. A single event, lost watch or overflow invalidates it.
    if poll(&mut fd, Some(&wait)) != Ok(0) {
        return Err(Failure::Stale);
    }
    Ok(())
}

pub(super) struct Alarm {
    pub(super) path: PathBuf,
    anchor: Root,
    events: OwnedFd,
    sources: Vec<Watch>,
}

impl Alarm {
    pub(super) fn arm(dir: &Path, missing: &[u8], direct: bool) -> Result<Self> {
        const XFS_MAGIC: u64 = 0x5846_5342;
        let path = std::path::absolute(dir).map_err(|_| Failure::Unavailable)?;
        let anchor = Root::read(&path)?;
        require(fs::canonicalize(&path).map_err(|_| Failure::Unavailable)? == path)?;
        if direct
            && rustix::fs::statfs(&path)
                .map_err(|_| Failure::Unavailable)?
                .f_type as u64
                != XFS_MAGIC
        {
            return Err(Failure::Unavailable);
        }
        let events =
            epoll::create(epoll::CreateFlags::CLOEXEC).map_err(|_| Failure::Unavailable)?;
        let mut alarm = Self {
            path,
            anchor,
            events,
            sources: vec![],
        };
        for (i, &mask) in missing.iter().enumerate() {
            let watch = alarm.register(i, mask)?;
            alarm.sources.push(watch);
        }
        alarm.check()?;
        Ok(alarm)
    }

    fn register(&self, i: usize, mask: u8) -> Result<Watch> {
        let watch = Watch::arm(&self.path.join(i.to_string()), mask, self.anchor.0, None)?;
        self.add(i, &watch)?;
        Ok(watch)
    }

    fn add(&self, i: usize, watch: &Watch) -> Result<()> {
        epoll::add(
            &self.events,
            &watch.fd,
            epoll::EventData::new_u64(i as u64),
            epoll::EventFlags::IN,
        )
        .map_err(|_| Failure::Unavailable)?;
        Ok(())
    }

    pub(super) fn standby(&self, i: usize, bits: u8, mask: u8) -> Result<Watch> {
        let at = Location::bank(&self.path, i, bits);
        let paths = (0..5)
            .filter(|r| mask & (1 << r) == 0)
            .map(|r| {
                let mut names = vec![format!("{r}.pack")];
                if r < K {
                    names.extend([format!("{r}.keys"), format!("{r}.root")]);
                }
                (at.role(r), names)
            })
            .collect();
        Watch::observe(self.anchor.0, true, paths)
    }

    pub(super) fn include(&mut self, watch: Watch) -> Result<()> {
        self.add(self.sources.len(), &watch)?;
        self.sources.push(watch);
        self.check()
    }

    pub(super) fn select(&mut self, i: usize, watch: Watch) -> Result<Watch> {
        self.add(i, &watch)?;
        self.check()?;
        epoll::delete(&self.events, &self.sources[i].fd).map_err(|_| Failure::Unavailable)?;
        Ok(std::mem::replace(&mut self.sources[i], watch))
    }

    pub(super) fn count(&self) -> usize {
        self.sources.iter().map(|s| s.count).sum()
    }

    pub(super) fn identity(&self, i: usize) -> Result<Arc<()>> {
        self.sources
            .get(i)
            .map(|w| w.id.clone())
            .ok_or(Failure::Invalid)
    }

    pub(super) fn retain(&self, i: usize, mask: u8, role: usize) -> Result<Watch> {
        Watch::arm(
            &self.path.join(i.to_string()),
            mask,
            self.anchor.0,
            Some(role),
        )
    }

    // Called only after all readers have drained and the prior grant is dead.
    pub(super) fn replace(&mut self, i: usize, mask: u8) -> Result<()> {
        let fresh = self.register(i, mask)?;
        epoll::delete(&self.events, &self.sources[i].fd).map_err(|_| Failure::Unavailable)?;
        self.sources[i] = fresh;
        self.check()
    }

    pub(super) fn check(&self) -> Result<()> {
        if Root::read(&self.path)? != self.anchor {
            return Err(Failure::Stale);
        }
        quiet(&self.events)
    }

    #[cfg(test)]
    pub(super) fn lose_watch(&self) -> Result<()> {
        let q = &self.sources[0];
        inotify::remove_watch(&q.fd, q.directory).map_err(|_| Failure::Unavailable)
    }
}
