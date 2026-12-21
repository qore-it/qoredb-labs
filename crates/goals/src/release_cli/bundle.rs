use super::*;
use crate::{check_store, performance};
#[cfg(test)]
mod tests;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    time::Duration,
};

const STORE_PLAN: &[u8] = include_bytes!("../../../../examples/check-store.json");
const PERFORMANCE_PLAN: &[u8] = include_bytes!("../../../../examples/release-performance.json");
const NOTICE: &[u8] = include_bytes!("../../../../docs/releases/CANDIDATE.md");
const MANIFEST: &str = "manifest.json";
const MAX_REPORTS: usize = 64 << 20;

type Files = BTreeMap<String, Vec<u8>>;

pub(super) struct Package {
    pub revision: String,
    pub plan: Vec<u8>,
    pub candidate: Candidate,
    pub store: Value,
    pub performance: Value,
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

fn fixed() -> [(&'static str, &'static [u8]); 3] {
    [
        ("store-plan.json", STORE_PLAN),
        ("performance-plan.json", PERFORMANCE_PLAN),
        ("CANDIDATE.md", NOTICE),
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

fn manifest(files: &Files, id: &str) -> Result<(Vec<u8>, Package)> {
    revision(id)?;
    for (name, bytes) in fixed() {
        require(
            files[name] == bytes,
            "wrong release control or operator notice",
        )?;
    }
    let plan = Plan::parse(&files["plan.json"])?;
    let binary = &files["qoredb"];
    let size = binary.len() as u64;
    let pin = sha256_hex(binary);
    let store = check_store::release::summary(&pin, size, &files["store-report.json"])?;
    let mut expected = paths();
    let performance =
        performance::release::summary(&pin, size, &files["performance-report.json"], |path| {
            let name = expected
                .remove(path)
                .ok_or_else(|| invalid("unexpected or repeated performance path"))?;
            Ok(files[&name].clone())
        })?;
    require(
        expected.is_empty(),
        "not all paired performance evidence was checked",
    )?;
    let hashes = files
        .iter()
        .map(|(name, raw)| (name, json!({"sha256":sha256_hex(raw),"bytes":raw.len()})))
        .collect::<BTreeMap<_, _>>();
    let plan_sha256 = sha256_hex(&files["plan.json"]);
    let manifest = json!({"schema":"qoredb-goals/release-bundle/v1","profile":PROFILE,
        "release_id":plan.name(),"version":env!("CARGO_PKG_VERSION"),"revision":id,
        "binary_sha256":pin,"plan_sha256":plan_sha256,"target_logical_bytes":plan.target_logical_bytes,
        "store":store,"performance":performance,"files":hashes,
        "qualification_evidence":false,"production_approved":false,"deployment_authorized":false});
    let raw = serde_json::to_vec_pretty(&manifest)?;
    let candidate = Candidate {
        manifest_sha256: sha256_hex(&raw),
        binary_sha256: pin,
        plan_sha256,
        store_passed: store["passed"] == true,
        performance_passed: performance["passed"] == true,
    };
    Ok((
        raw,
        Package {
            revision: id.to_string(),
            plan: files["plan.json"].clone(),
            candidate,
            store,
            performance,
        },
    ))
}

pub(super) fn stage(cli: &Cli, plan: Vec<u8>, out: &Path) -> Result<Package> {
    let id = required(cli, "revision")?;
    revision(id)?;
    let (binary, _) = check_store::process::trusted_binary(required(cli, "bin")?)?;
    let root = Path::new(required(cli, "performance")?);
    let store = Path::new(required(cli, "store")?);
    files::directory(root)?;
    let mut inputs = Files::new();
    inputs.insert("plan.json".into(), plan);
    inputs.insert("qoredb".into(), files::read(&binary, files::BINARY_MAX)?);
    for (name, bytes) in fixed() {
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
    let (raw, package) = manifest(&inputs, id)?;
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
        check_store::process::sha256_file(&binary)?.0 == package.candidate.binary_sha256,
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

pub(super) fn verify(root: &Path, pin: &str) -> Result<Package> {
    require(is_sha256(pin), "invalid manifest pin")?;
    let mut names = paths().into_values().collect::<BTreeSet<_>>();
    names.extend(fixed().map(|(k, _)| k.to_string()));
    names.extend(
        [
            MANIFEST,
            "qoredb",
            "plan.json",
            "store-report.json",
            "performance-report.json",
        ]
        .map(String::from),
    );
    inventory(root, &names)?;
    let raw = files::read(&root.join(MANIFEST), files::REPORT_MAX)?;
    require(sha256_hex(&raw) == pin, "release manifest digest changed")?;
    let report: Value = serde_json::from_slice(&raw)?;
    let id = report["revision"]
        .as_str()
        .ok_or_else(|| invalid("missing release revision"))?;
    let mut inputs = Files::new();
    for name in &names {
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
    let (expected, package) = manifest(&inputs, id)?;
    require(
        expected == raw,
        "manifest does not match reconstructed release",
    )?;
    inventory(root, &names)?;
    Ok(package)
}
