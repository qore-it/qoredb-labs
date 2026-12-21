use super::*;
mod manifest;
use crate::{check_store, performance};
use qoredb_goals::registry::{self, Proposal};
#[cfg(test)]
mod tests;
use manifest::assemble;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    time::Duration,
};

const STORE_PLAN: &[u8] = include_bytes!("../../../../examples/check-store.json");
const PERFORMANCE_PLAN: &[u8] = include_bytes!("../../../../examples/release-performance.json");
const NOTICE_V1: &[u8] = include_bytes!("../../../../docs/releases/CANDIDATE.md");
const NOTICE_V2: &[u8] = include_bytes!("../../../../docs/releases/REVIEW.md");
const MANIFEST: &str = "manifest.json";
const MAX_REPORTS: usize = 64 << 20;
const SCHEMA_V1: &str = "qoredb-goals/release-bundle/v1";
const SCHEMA_V2: &str = "qoredb-goals/release-bundle/v2";

type Files = BTreeMap<String, Vec<u8>>;

#[derive(Debug)]
pub(super) struct Package {
    pub revision: String,
    pub plan: Vec<u8>,
    pub candidate: Candidate,
    pub store: Value,
    pub performance: Value,
    pub source_sha256: Option<String>,
    pub source: Option<Value>,
    pub source_name: Option<String>,
    pub binary_bytes: u64,
    pub binary_included: bool,
}

#[derive(Default)]
pub(super) struct External<'a> {
    pub bin: Option<&'a str>,
    pub registry: Option<&'a Path>,
}

enum BundleKind<'a> {
    V1,
    V2 {
        source_sha256: &'a str,
        proposal: &'a Proposal,
        binary_sha256: &'a str,
        binary_bytes: u64,
    },
}

fn revision(id: &str) -> Result<()> {
    require(
        id.len() == 40
            && id
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            && id.bytes().any(|b| b != b'0'),
        "use the full lowercase 40-hex jj commit id for --revision",
    )
}

fn paths() -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    for scenario in 1..=2 {
        for repetition in 1..=9 {
            for side in ["baseline", "candidate"] {
                let path = format!("{scenario:02}/r{repetition:02}-{side}/report.json");
                files.insert(
                    path,
                    format!("bench-{scenario:02}-r{repetition:02}-{side}.json"),
                );
            }
        }
    }
    files
}

fn fixed_v1() -> [(&'static str, &'static [u8]); 3] {
    [
        ("store-plan.json", STORE_PLAN),
        ("performance-plan.json", PERFORMANCE_PLAN),
        ("CANDIDATE.md", NOTICE_V1),
    ]
}

fn fixed_v2() -> [(&'static str, &'static [u8]); 3] {
    [
        ("store-plan.json", STORE_PLAN),
        ("performance-plan.json", PERFORMANCE_PLAN),
        ("REVIEW.md", NOTICE_V2),
    ]
}

fn bounded_add(files: &mut Files, name: &str, raw: Vec<u8>) -> Result<()> {
    let used: usize = files
        .iter()
        .filter(|(k, _)| k.as_str() != "qoredb")
        .map(|(_, v)| v.len())
        .sum();
    require(
        used + raw.len() <= MAX_REPORTS && files.insert(name.into(), raw).is_none(),
        "release reports exceed the budget or repeat a path",
    )
}

fn checked_source(id: &str, pin: &str, proposal: &Proposal) -> Result<()> {
    require(is_sha256(pin), "invalid source pin")?;
    let source = &proposal.source;
    require(
        source.revision == id,
        "registered source revision differs from --revision",
    )?;
    require(
        source.version == env!("CARGO_PKG_VERSION"),
        "registered source version differs from the release tool",
    )?;
    source.validate()
}

#[cfg(test)]
fn manifest(files: &Files, id: &str) -> Result<(Vec<u8>, Package)> {
    assemble(files, id, &BundleKind::V1)
}

fn manifest_v2(
    files: &Files,
    id: &str,
    source_sha256: &str,
    proposal: &Proposal,
    binary_sha256: &str,
    binary_bytes: u64,
) -> Result<(Vec<u8>, Package)> {
    assemble(
        files,
        id,
        &BundleKind::V2 {
            source_sha256,
            proposal,
            binary_sha256,
            binary_bytes,
        },
    )
}

pub(super) fn stage(cli: &Cli, plan: Vec<u8>, out: &Path) -> Result<Package> {
    let id = required(cli, "revision")?;
    revision(id)?;
    let source_pin = required(cli, "source-sha256")?;
    let registry_dir = Path::new(required(cli, "registry")?);
    require(is_sha256(source_pin), "invalid source pin")?;
    let proposal = registry::lookup(registry_dir, source_pin)?;
    checked_source(id, source_pin, &proposal)?;
    registry::check_output(registry_dir, out)?;
    let (binary, _) = check_store::process::trusted_binary(required(cli, "bin")?)?;
    let raw_binary = files::read(&binary, files::BINARY_MAX)?;
    let binary_sha = sha256_hex(&raw_binary);
    let binary_bytes = raw_binary.len() as u64;
    drop(raw_binary);
    let root = Path::new(required(cli, "performance")?);
    let store = Path::new(required(cli, "store")?);
    files::directory(root)?;
    let mut inputs = Files::new();
    inputs.insert("plan.json".into(), plan);
    for (name, bytes) in fixed_v2() {
        inputs.insert(name.into(), bytes.to_vec());
    }
    bounded_add(
        &mut inputs,
        "store-report.json",
        files::read(store, files::REPORT_MAX)?,
    )?;
    let report = "performance-report.json";
    bounded_add(
        &mut inputs,
        report,
        files::read(&root.join(report), files::REPORT_MAX)?,
    )?;
    for (relative, name) in paths() {
        let path = root.join(relative);
        let parent = path.parent().unwrap();
        files::directory(parent.parent().unwrap())?;
        files::directory(parent)?;
        bounded_add(&mut inputs, &name, files::read(&path, files::REPORT_MAX)?)?;
    }
    let (raw, package) = manifest_v2(
        &inputs,
        id,
        source_pin,
        &proposal,
        &binary_sha,
        binary_bytes,
    )?;
    let version = check_store::process::run(
        &binary,
        &["--version".to_string()],
        Duration::from_secs(10),
        0,
    )?;
    require(
        version.stdout.trim() == concat!("qoredb ", env!("CARGO_PKG_VERSION")),
        "candidate and release tool versions differ",
    )?;
    require(
        check_store::process::sha256_file(&binary)? == (binary_sha.clone(), binary_bytes),
        "trusted binary changed during staging",
    )?;
    files::begin(out)?;
    for (name, data) in inputs {
        files::store(out, &name, &data)?;
    }
    files::store(out, MANIFEST, &raw)?;
    files::finish(out)?;
    Ok(package)
}

fn inventory(root: &Path, expected: &BTreeSet<String>) -> Result<()> {
    files::directory(root)?;
    let mut seen = 0;
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| invalid("non-UTF8 release member"))?;
        require(expected.contains(&name), "unlisted release file")?;
        files::check_member(&entry.path(), &name)?;
        seen += 1;
    }
    require(seen == expected.len(), "missing release files")
}

fn names(fixed: [(&'static str, &'static [u8]); 3], binary: bool) -> BTreeSet<String> {
    let mut names = paths().into_values().collect::<BTreeSet<_>>();
    names.extend(fixed.map(|(k, _)| k.to_string()));
    names.extend(
        [
            MANIFEST,
            "plan.json",
            "store-report.json",
            "performance-report.json",
        ]
        .map(String::from),
    );
    if binary {
        names.insert("qoredb".into());
    }
    names
}

fn read_members(root: &Path, names: &BTreeSet<String>, report: &Value) -> Result<Files> {
    let mut inputs = Files::new();
    for name in names {
        if name == MANIFEST {
            continue;
        }
        let max = match name.as_str() {
            "qoredb" => files::BINARY_MAX,
            "plan.json" => 65536,
            _ => files::REPORT_MAX,
        };
        let data = files::read(&root.join(name), max)?;
        let file = &report["files"][name];
        require(
            file["bytes"] == data.len() && file["sha256"] == sha256_hex(&data),
            &format!("release member changed: {name}"),
        )?;
        if name == "qoredb" {
            inputs.insert(name.to_string(), data);
        } else {
            bounded_add(&mut inputs, name, data)?;
        }
    }
    Ok(inputs)
}

pub(super) fn verify(root: &Path, pin: &str, external: External<'_>) -> Result<Package> {
    require(is_sha256(pin), "invalid manifest pin")?;
    let raw = files::read(&root.join(MANIFEST), files::REPORT_MAX)?;
    require(sha256_hex(&raw) == pin, "release manifest digest changed")?;
    let report: Value = serde_json::from_slice(&raw)?;
    let schema = report["schema"]
        .as_str()
        .ok_or_else(|| invalid("missing release bundle schema"))?;
    let id = report["revision"]
        .as_str()
        .ok_or_else(|| invalid("missing release revision"))?;
    match schema {
        SCHEMA_V1 => verify_v1(root, &raw, &report, id, external),
        SCHEMA_V2 => verify_v2(root, &raw, &report, id, external),
        _ => Err(invalid("unsupported release bundle schema")),
    }
}

fn verify_v1(
    root: &Path,
    raw: &[u8],
    report: &Value,
    id: &str,
    external: External<'_>,
) -> Result<Package> {
    require(
        external.bin.is_none() && external.registry.is_none(),
        "legacy v1 packet verification does not accept --bin or --registry",
    )?;
    let names = names(fixed_v1(), true);
    inventory(root, &names)?;
    let inputs = read_members(root, &names, report)?;
    let (expected, package) = assemble(&inputs, id, &BundleKind::V1)?;
    require(
        expected == raw,
        "manifest does not match reconstructed release",
    )?;
    inventory(root, &names)?;
    Ok(package)
}

fn verify_v2(
    root: &Path,
    raw: &[u8],
    report: &Value,
    id: &str,
    external: External<'_>,
) -> Result<Package> {
    let bin = external
        .bin
        .ok_or_else(|| invalid("v2 packet verification requires --bin"))?;
    let registry_dir = external
        .registry
        .ok_or_else(|| invalid("v2 packet verification requires --registry"))?;
    revision(id)?;
    let source_pin = report["source_sha256"]
        .as_str()
        .ok_or_else(|| invalid("missing pinned source digest"))?;
    require(
        report["binary_included"].as_bool() == Some(false),
        "v2 packet must be evidence-only with no bundled executable",
    )?;
    let (binary, _) = check_store::process::trusted_binary(bin)?;
    let raw_binary = files::read(&binary, files::BINARY_MAX)?;
    let binary_sha = sha256_hex(&raw_binary);
    let binary_bytes = raw_binary.len() as u64;
    drop(raw_binary);
    require(
        report["binary_sha256"].as_str() == Some(binary_sha.as_str())
            && report["binary_bytes"].as_u64() == Some(binary_bytes),
        "external binary did not match the manifest identity",
    )?;
    let proposal = registry::lookup(registry_dir, source_pin)?;
    checked_source(id, source_pin, &proposal)?;
    let names = names(fixed_v2(), false);
    inventory(root, &names)?;
    let inputs = read_members(root, &names, report)?;
    let (expected, package) = manifest_v2(
        &inputs,
        id,
        source_pin,
        &proposal,
        &binary_sha,
        binary_bytes,
    )?;
    require(
        expected == raw,
        "manifest does not match reconstructed release",
    )?;
    inventory(root, &names)?;
    Ok(package)
}
