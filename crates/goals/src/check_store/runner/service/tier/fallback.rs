//! A moved prefix has no local fallback when its external bytes are gone.
use super::super::{Result, Run, ensure};
use super::fixture::Fixture;
use crate::check_store::tier as evidence;
use std::path::{Path, PathBuf};

pub(super) const MISSING: &str = "referenced tier object is missing";
pub(super) const CHANGED: &str = "tier object checksum mismatch";

fn work(run: &Run<'_>) -> PathBuf {
    PathBuf::from(&run.session.work)
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<u64> {
    let files = super::files::inventory(Path::new(&f.dir))?;
    ensure(
        files.count() == evidence::SEALED_RANGES,
        "the fallback probe needs the routed prefix",
    )?;
    let cut = evidence::FIRST.to_string();

    let (copy, external) =
        super::files::duplicate(&work(run), &f.root, &f.dir, "tier-fallback-missing")?;
    for name in &files.names {
        std::fs::remove_file(Path::new(&external).join(name))?;
    }
    run.refused(
        vec![
            "point".into(),
            copy.clone(),
            "/tier/a".into(),
            format!("--at={cut}"),
            "--tier-dir".into(),
            external.clone(),
        ],
        MISSING,
    )?;
    run.refused(
        vec![
            "feed".into(),
            copy,
            format!("--at={cut}"),
            "--envelope".into(),
            "--tier-dir".into(),
            external,
        ],
        MISSING,
    )?;

    let (copy, external) =
        super::files::duplicate(&work(run), &f.root, &f.dir, "tier-fallback-changed")?;
    for name in &files.names {
        super::files::corrupt(&Path::new(&external).join(name))?;
    }
    run.refused(
        vec![
            "point".into(),
            copy,
            "/tier/b".into(),
            format!("--at={cut}"),
            "--tier-dir".into(),
            external,
        ],
        CHANGED,
    )?;
    Ok(3)
}
