use super::*;
use rustix::fs::OFlags;
use std::{
    fs::OpenOptions,
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
};

pub(super) const LABS_FILES: &[&str] = &[
    "docs/contract.md",
    "docs/query-semantics.md",
    "crates/engine/Cargo.toml",
    "crates/engine/src/lib.rs",
    "crates/cli/Cargo.toml",
    "crates/cli/src/main.rs",
    "crates/goals/src/registry.rs",
    "crates/goals/src/registry/production.rs",
    "crates/goals/src/registry/coordination.rs",
    "crates/goals/src/registry/coordination/surfaces.rs",
    "crates/goals/src/registry_cli.rs",
    "crates/goals/src/registry_cli/evidence.rs",
    "crates/goals/src/release.rs",
    "crates/goals/src/release/review.rs",
    "crates/goals/src/release_cli.rs",
    "crates/goals/src/release_cli/bundle/manifest.rs",
    "examples/check-store.json",
    "examples/release-performance.json",
];
pub(super) const PRODUCTION_FILES: &[&str] = &[
    "source.json",
    "requirements/single-node.json",
    "qualification/performance.json",
    "qualification/verifier.json",
    "releases/candidate.json",
    "Cargo.toml",
    "Cargo.lock",
    "src/main.rs",
    "src/build.rs",
    "src/build/publish.rs",
    "src/files.rs",
    "src/project.rs",
    "src/runs.rs",
    "src/qualification.rs",
    "src/qualification/stage.rs",
    "src/qualification/validate.rs",
    "src/qualification/validate/reports.rs",
    "src/release.rs",
];

pub(super) fn read(root: &Path, name: &str) -> Result<Vec<u8>> {
    let path = root.join(name);
    let io = |e: std::io::Error| GoalError::Invalid(format!("{}: {e}", path.display()));
    check(
        path.canonicalize().map_err(io)? == path,
        "peer input must not follow links",
    )?;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32)
        .open(&path)
        .map_err(io)?;
    let meta = file.metadata()?;
    check(
        meta.is_file() && meta.nlink() == 1 && (1..=4 << 20).contains(&meta.len()),
        "invalid peer input type or size",
    )?;
    let mut raw = Vec::new();
    (&file).take(meta.len() + 1).read_to_end(&mut raw)?;
    let stamp = |m: &fs::Metadata| (m.dev(), m.ino(), m.len(), m.ctime(), m.ctime_nsec());
    check(
        raw.len() as u64 == meta.len()
            && stamp(&meta) == stamp(&file.metadata()?)
            && stamp(&meta) == stamp(&path.symlink_metadata()?),
        "peer input changed during read",
    )?;
    Ok(raw)
}

#[derive(Serialize)]
pub(super) struct Surface {
    pub(super) sha256: String,
    files: BTreeMap<String, String>,
}

impl Surface {
    pub(super) fn parse<T: DeserializeOwned>(&self, root: &Path, name: &str) -> Result<T> {
        let raw = read(root, name)?;
        check(
            self.files.get(name) == Some(&sha256_hex(&raw)),
            "peer file changed during review",
        )?;
        Ok(serde_json::from_slice(&raw)?)
    }
}

pub(super) fn summarize(root: &Path, names: &[&str]) -> Result<Surface> {
    let files = names
        .iter()
        .map(|name| Ok((name.to_string(), sha256_hex(&read(root, name)?))))
        .collect::<Result<BTreeMap<_, _>>>()?;
    Ok(Surface {
        sha256: digest_of(&files)?,
        files,
    })
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Candidate {
    schema: String,
    release: String,
    source_sha256: String,
    plan_sha256: String,
    performance_sha256: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Verifier {
    schema: String,
    revision: String,
}

pub(super) fn candidate(
    root: &Path,
    s: &Surface,
    source: &Selection,
    version: &str,
    blockers: &mut Vec<String>,
) -> Result<Value> {
    let spec: Candidate = s.parse(root, "releases/candidate.json")?;
    let verifier: Verifier = s.parse(root, "qualification/verifier.json")?;
    check(
        spec.schema == "qoredb/candidate/v1" && verifier.schema == "qoredb/verifier/v1",
        "unexpected owner contract version",
    )?;
    revision(&verifier.revision)?;
    let plan: crate::release::Plan = s.parse(root, "requirements/single-node.json")?;
    plan.validate()?;
    if spec.release != format!("{version}-rc.{}", plan.candidate)
        || spec.source_sha256 != source.source_sha256
        || spec.plan_sha256 != s.files["requirements/single-node.json"]
        || spec.performance_sha256 != s.files["qualification/performance.json"]
    {
        blockers
            .push("production candidate differs from selected source, release or plan pins".into());
    }
    Ok(
        json!({"release":spec.release,"verifier_revision":verifier.revision,"target_logical_bytes":plan.target_logical_bytes,
        "limits_configured":plan.limits.is_some(),"plan_sha256":spec.plan_sha256,"performance_sha256":spec.performance_sha256}),
    )
}
