//! Physical member mapping and closed-root shape for a sealed package.

use std::fs::{self, File};
use std::path::Path;

use qoredb::quorum::{Config, Design};

/// Every physical member keeps exactly these four visible stores.
pub const STORES: [&str; 4] = ["ledger", "view", "data/a", "data/b"];
/// Physical byte budget for one sealed package, independent of logical capacity.
pub const MAX_BYTES: u64 = 256 * 1024 * 1024;

const LEARNER: &str = "learner";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Member {
    pub(super) name: &'static str,
    pub(super) id: u8,
    pub(super) voter: bool,
}

const GENESIS: [Member; 4] = [
    Member {
        name: "0",
        id: 0,
        voter: true,
    },
    Member {
        name: "1",
        id: 1,
        voter: true,
    },
    Member {
        name: "2",
        id: 2,
        voter: true,
    },
    Member {
        name: LEARNER,
        id: 3,
        voter: false,
    },
];

const PROMOTED: [Member; 3] = [
    Member {
        name: LEARNER,
        id: 0,
        voter: true,
    },
    Member {
        name: "1",
        id: 1,
        voter: true,
    },
    Member {
        name: "2",
        id: 2,
        voter: true,
    },
];

/// Resolve the sealed member set from the trusted configuration.
pub(super) fn plan(config: &Config) -> crate::Result<Vec<Member>> {
    if config.design != Design::Complete {
        return Err(format!(
            "unsupported design {:?}: packages seal only the inline Complete quorum",
            config.design
        ));
    }
    let [x, y, z] = config.placement;
    if x == y || y == z || x == z {
        return Err("configuration placement must name three distinct failure domains".into());
    }
    match config.generation {
        1 => Ok(GENESIS.to_vec()),
        2 => Ok(PROMOTED.to_vec()),
        other => Err(format!(
            "unsupported generation {other}: only 1 (genesis with learner) and 2 (learner promoted as member 0) are sealed"
        )),
    }
}

/// Sorted entry names of one directory.
pub(super) fn entries(dir: &Path) -> crate::Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in super::io(fs::read_dir(dir))? {
        let entry = super::io(entry)?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| format!("non-UTF-8 entry in {}", dir.display()))?;
        names.push(name);
    }
    names.sort();
    Ok(names)
}

/// The closed root holds exactly the sealed member directories.
pub(super) fn check_root(root: &Path, plan: &[Member]) -> crate::Result<()> {
    let mut expected: Vec<String> = plan.iter().map(|m| m.name.to_owned()).collect();
    expected.sort();
    let found = entries(root)?;
    if found != expected {
        return Err(format!(
            "root entries {found:?} do not match the sealed member set {expected:?}: stale generation or changed topology"
        ));
    }
    for m in plan {
        let member = root.join(m.name);
        ensure_real_dir(&member)?;
        ensure_real_dir(&member.join("data"))?;
        expect_entries(
            &member,
            &["data", "ledger", "view"],
            &format!("member {}", m.name),
        )?;
        expect_entries(
            &member.join("data"),
            &["a", "b"],
            &format!("member {} data", m.name),
        )?;
    }
    Ok(())
}

pub(super) fn expect_entries(dir: &Path, want: &[&str], what: &str) -> crate::Result<()> {
    let mut expected: Vec<String> = want.iter().map(|name| (*name).to_owned()).collect();
    expected.sort();
    let found = entries(dir)?;
    if found != expected {
        return Err(format!(
            "{what} at {} holds {found:?}, expected exactly {expected:?}",
            dir.display()
        ));
    }
    Ok(())
}

pub(super) fn ensure_real_dir(path: &Path) -> crate::Result<()> {
    let meta = super::io(fs::symlink_metadata(path))?;
    if !meta.file_type().is_dir() || meta.file_type().is_symlink() {
        return Err(format!("{} is not a real directory", path.display()));
    }
    Ok(())
}

pub(super) fn ensure_absent(path: &Path) -> crate::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(format!("{} already exists", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("I/O: {error}")),
    }
}

/// The location of `path` must not be `container` or below it.
pub(super) fn ensure_outside(container: &Path, path: &Path) -> crate::Result<()> {
    let inside = super::io(fs::canonicalize(container))?;
    let outside = super::io(fs::canonicalize(parent_dir(path)))?;
    if outside == inside || outside.starts_with(&inside) {
        return Err(format!(
            "{} lies inside {}",
            path.display(),
            container.display()
        ));
    }
    Ok(())
}

pub(super) fn parent_dir(path: &Path) -> &Path {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

pub(super) fn sync(dir: &Path) -> crate::Result<()> {
    super::io(File::open(dir).and_then(|file| file.sync_all()))?;
    Ok(())
}
