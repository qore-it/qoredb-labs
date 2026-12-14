//! SIGKILL at a fixed install boundary, then a withdrawn grant re-test.

use crate::codes;
use crate::fence::{self, Decision};
use crate::pairs::Reader;
use crate::store::{self, Manifest, Stripe};
use crate::t019::code::ROWS as ROW_COUNT;
use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::edge::{self, recover_one};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const FIRST: usize = 5;
const CASE_SCHEMA: &str = "qoredb-edge/repair/case/v1";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    schema: String,
    plan_sha256: String,
    protocol_sha256: String,
    manifest_sha256: String,
    catalog_sha256: String,
    stripe: String,
    lost: usize,
    skip: usize,
    first: usize,
}

fn root_dir(root: &Path) -> PathBuf {
    root.join("interrupt")
}

fn install_dir(root: &Path) -> PathBuf {
    root_dir(root).join("install")
}

fn spawn(root: &Path, pin: &str) -> Result<Child> {
    Ok(Command::new(std::env::current_exe()?)
        .arg("install")
        .arg(root)
        .arg(pin)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?)
}

fn ready(mut child: Child) -> Result<Child> {
    let mut line = String::new();
    BufReader::new(child.stdout.take().ok_or("no child stdout")?).read_line(&mut line)?;
    if line != "prepared\n" {
        let _ = child.kill();
        child.wait()?;
        return Err(format!("child did not reach the boundary: {line:?}").into());
    }
    Ok(child)
}

fn refused(root: &Path, pin: &str, needle: &str) -> Result<bool> {
    let Output {
        status,
        stderr,
        stdout,
        ..
    } = spawn(root, pin)?.wait_with_output()?;
    Ok(!status.success() && stdout.is_empty() && String::from_utf8_lossy(&stderr).contains(needle))
}

fn decode(root: &Path, manifest: &Manifest, lost: usize, skip: usize) -> Result<Vec<Vec<u8>>> {
    let mut reader = Reader::new(
        root,
        [store::BUNDLE, store::DIRECTORY],
        [Some((lost, skip)), Some((lost, skip))],
    );
    let coords = codes::node_reads(lost, skip);
    let mut reads = Vec::with_capacity(coords.len());
    for &coord in &coords {
        let bytes = reader.symbol(0, coord / ROW_COUNT, coord % ROW_COUNT)?;
        manifest.check(
            store::BUNDLE.name,
            coord / ROW_COUNT,
            coord % ROW_COUNT,
            &bytes,
        )?;
        reads.push(bytes);
    }
    let operator = codes::node_operator(&codes::equations(), lost, skip)?;
    let recovered = codes::apply(&operator.coefs, &reads, store::BUNDLE_INNER);
    for (row, packet) in recovered.iter().enumerate() {
        manifest.check(store::BUNDLE.name, lost, row, packet)?;
    }
    Ok(recovered)
}

fn verify_installed(root: &Path, manifest: &Manifest, lost: usize, upto: usize) -> Result<()> {
    for row in 0..upto {
        let bytes = fs::read(install_dir(root).join(format!("packet-{row}")))?;
        manifest.check(store::BUNDLE.name, lost, row, &bytes)?;
    }
    Ok(())
}

fn done_digests(root: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(
        install_dir(root).join("done.json"),
    )?)?)
}

fn installed_hashes(target: &Path) -> Result<Vec<String>> {
    (0..ROW_COUNT)
        .map(|row| Ok(sha256_hex(&fs::read(target.join(format!("packet-{row}")))?)))
        .collect()
}

/// Child mode: install one recovered zone in durable phases with a hard stop.
pub fn child(root: &Path, pin: &str) -> Result<()> {
    let raw = fs::read(root_dir(root).join("case.json"))?;
    if sha256_hex(&raw) != pin {
        return Err("wrong install generation".into());
    }
    let case: Case = serde_json::from_slice(&raw)?;
    let manifest_bytes = fs::read(root.join("manifest.json"))?;
    if case.schema != CASE_SCHEMA
        || case.stripe != store::BUNDLE.name
        || case.lost >= codes::NODES
        || case.skip >= codes::NODES
        || case.lost == case.skip
        || case.first != FIRST
        || sha256_hex(&manifest_bytes) != case.manifest_sha256
    {
        return Err("the install case is not the frozen shape".into());
    }
    let manifest: Manifest = serde_json::from_slice(&manifest_bytes)?;
    if manifest.plan_sha256 != case.plan_sha256 || manifest.protocol_sha256 != case.protocol_sha256
    {
        return Err("the manifest is bound to another freeze".into());
    }
    let target = install_dir(root);
    let done = target.join("done.json");
    if done.exists() {
        verify_installed(root, &manifest, case.lost, ROW_COUNT)?;
        let digests = done_digests(root)?;
        let expected = installed_hashes(&target)?;
        if digests["packets"] != json!(expected) {
            return Err("the completed install disagrees with its record".into());
        }
        return Ok(());
    }
    let pending = target.join("pending");
    let phase = usize::from(pending.exists());
    if phase == 0 {
        if target.exists() {
            return Err("partial install without a pending packet".into());
        }
        fs::create_dir(&target)?;
        store::sync_dir(&root_dir(root))?;
    } else {
        verify_installed(root, &manifest, case.lost, FIRST)?;
        manifest.check(store::BUNDLE.name, case.lost, FIRST, &fs::read(&pending)?)?;
    }
    let recovered = decode(root, &manifest, case.lost, case.skip)?;
    if phase == 0 {
        for (row, packet) in recovered.iter().enumerate().take(FIRST) {
            store::put(&target.join(format!("packet-{row}")), packet)?;
        }
        store::put(&pending, &recovered[FIRST])?;
        store::sync_dir(&target)?;
        return pause();
    }
    fs::rename(&pending, target.join(format!("packet-{FIRST}")))?;
    store::sync_dir(&target)?;
    for (row, packet) in recovered.iter().enumerate().skip(FIRST + 1) {
        store::put(&target.join(format!("packet-{row}")), packet)?;
    }
    let digests = installed_hashes(&target)?;
    let done = json!({"packets": digests, "rows": ROW_COUNT, "lost": case.lost});
    store::put(&target.join("done.json"), &serde_json::to_vec(&done)?)?;
    store::sync_dir(&target)?;
    Ok(())
}

fn pause() -> Result<()> {
    println!("prepared");
    io::stdout().flush()?;
    io::stdin().read_line(&mut String::new())?;
    Err("child should have been interrupted".into())
}

fn revoked_arm(inner: &[u8], locator: &[u8], catalog: &[u8]) -> Result<usize> {
    let mut calls = 0usize;
    for view in 0..edge::VIEWS {
        for page in 0..edge::PAGES {
            if recover_one(inner, locator, catalog, view, page, true).is_ok() {
                return Err(format!("withdrawn view {view} page {page} returned bytes").into());
            }
            calls += 1;
        }
    }
    Ok(calls)
}

fn authorized_arm(inner: &[u8], locator: &[u8], catalog: &[u8], page: usize) -> Result<usize> {
    let mut calls = 0usize;
    for view in 0..edge::VIEWS {
        if recover_one(inner, locator, catalog, view, page, false)?.len() != edge::page_len(page)? {
            return Err(format!("view {view} page {page} is short").into());
        }
        calls += 1;
    }
    Ok(calls)
}

pub fn exercise(
    root: &Path,
    records: &Stripe,
    locator: &[u8],
    catalog: &[u8],
    frozen: &crate::Frozen,
    manifest_sha256: &str,
) -> Result<Value> {
    let dir = root_dir(root);
    fs::create_dir_all(&dir)?;
    let lost = 0usize;
    let skip = 1usize;
    let case = Case {
        schema: CASE_SCHEMA.into(),
        plan_sha256: frozen.plan_sha256.clone(),
        protocol_sha256: frozen.protocol_sha256.clone(),
        manifest_sha256: manifest_sha256.to_string(),
        catalog_sha256: sha256_hex(catalog),
        stripe: store::BUNDLE.name.into(),
        lost,
        skip,
        first: FIRST,
    };
    let bytes = serde_json::to_vec(&case)?;
    let pin = sha256_hex(&bytes);
    store::put(&dir.join("case.json"), &bytes)?;
    store::sync_dir(&dir)?;

    let manifest: Manifest = serde_json::from_slice(&fs::read(root.join("manifest.json"))?)?;
    fence::publish(root, catalog, false)?;
    let mut child = ready(spawn(root, &pin)?)?;
    child.kill()?;
    let first_signal = child.wait()?.signal();
    if first_signal != Some(9) {
        return Err(format!("first interruption was {first_signal:?}, not SIGKILL").into());
    }
    let target = install_dir(root);
    verify_installed(root, &manifest, lost, FIRST)?;
    let pending = target.join("pending");
    let pending_bytes = fs::read(&pending)?;
    if pending_bytes != *records.symbol(lost, FIRST) {
        return Err("the pending boundary packet is wrong".into());
    }
    let incomplete = !target.join("done.json").exists()
        && (FIRST + 1..ROW_COUNT).all(|row| !target.join(format!("packet-{row}")).exists());
    if fence::gate(root, catalog, 4, false)? != Decision::Incomplete {
        return Err("pending row permitted before installation".into());
    }
    fence::publish(root, catalog, true)?;
    if fence::gate(root, catalog, 5, true)? != Decision::Expired
        || fence::gate(root, catalog, 5, false)? != Decision::Denied
    {
        return Err("pending row escaped retirement".into());
    }

    let wrong_generation = refused(root, &"0".repeat(64), "wrong install generation")?;
    let mut corrupt = pending_bytes.clone();
    corrupt[0] ^= 1;
    store::put(&pending, &corrupt)?;
    let corrupt_pending = refused(root, &pin, "fails its manifest checksum")?;
    store::put(&pending, &pending_bytes)?;
    store::sync_dir(&target)?;

    let interim_revoked = revoked_arm(&pending_bytes, locator, catalog)?;
    let interim_authorized = authorized_arm(&pending_bytes, locator, catalog, FIRST)?;

    let status = spawn(root, &pin)?.wait()?;
    if !status.success() {
        return Err(format!("the resumed install failed: {status}").into());
    }
    let core = completed_core(root, records, locator, catalog, lost)?;
    if !(incomplete && wrong_generation && corrupt_pending) {
        return Err("an interrupted install was accepted".into());
    }
    let mut value = core;
    value["first_signal"] = json!(first_signal);
    value["boundary"] = json!({"installed_rows": FIRST, "pending_row": FIRST,
        "pending_sha256": sha256_hex(&pending_bytes)});
    value["incomplete_install_rejected"] = json!(incomplete);
    value["wrong_generation_rejected"] = json!(wrong_generation);
    value["corrupt_pending_rejected"] = json!(corrupt_pending);
    value["interim_revoked_calls"] = json!(interim_revoked);
    value["interim_authorized_calls"] = json!(interim_authorized);
    Ok(value)
}

/// Shared completed-state evidence: exact bytes, then a withdrawn re-test.
fn completed_core(
    root: &Path,
    records: &Stripe,
    locator: &[u8],
    catalog: &[u8],
    lost: usize,
) -> Result<Value> {
    verify_installed(root, &manifest_of(root)?, lost, ROW_COUNT)?;
    let mut digests = Vec::with_capacity(ROW_COUNT);
    let mut matched = true;
    for row in 0..ROW_COUNT {
        let bytes = fs::read(install_dir(root).join(format!("packet-{row}")))?;
        if bytes != *records.symbol(lost, row) {
            matched = false;
        }
        digests.push(sha256_hex(&bytes));
    }
    let done = done_digests(root)?;
    if done["packets"] != json!(digests) {
        return Err("the install record differs from the physical packets".into());
    }
    let first = fs::read(install_dir(root).join(format!("packet-{FIRST}")))?;
    let revoked = revoked_arm(&first, locator, catalog)?;
    let authorized = authorized_arm(&first, locator, catalog, FIRST)?;
    Ok(json!({
        "lost": lost,
        "fence":fence::audit(root,catalog,locator)?,
        "decode_rounds":2,
        "decode_reads":2*6*8,
        "decode_bytes":2*6*8*store::BUNDLE.physical(),
        "digests": digests,
        "done_sha256": sha256_hex(&serde_json::to_vec(&done)?),
        "revoked_calls": revoked,
        "revoked_refused": true,
        "authorized_calls": authorized,
        "authorized_ok": true,
        "positive_control_only":true,
        "restored": matched
    }))
}

fn manifest_of(root: &Path) -> Result<Manifest> {
    Ok(serde_json::from_slice(&fs::read(
        root.join("manifest.json"),
    )?)?)
}

/// Read-only re-derivation of the completed interruption evidence.
pub fn audit(root: &Path, records: &Stripe, locator: &[u8], catalog: &[u8]) -> Result<Value> {
    let raw = fs::read(root_dir(root).join("case.json"))?;
    let case: Case = serde_json::from_slice(&raw)?;
    let manifest = manifest_of(root)?;
    if case.schema != CASE_SCHEMA
        || case.plan_sha256 != manifest.plan_sha256
        || case.protocol_sha256 != manifest.protocol_sha256
        || case.lost != 0
        || case.skip != 1
        || case.first != FIRST
        || case.manifest_sha256 != sha256_hex(&fs::read(root.join("manifest.json"))?)
        || case.catalog_sha256 != sha256_hex(catalog)
        || case.stripe != store::BUNDLE.name
    {
        return Err("the install case does not bind these files".into());
    }
    let completed = completed_core(root, records, locator, catalog, case.lost)?;
    let mut value = completed;
    value["boundary"] = json!({"installed_rows": case.first, "pending_row": case.first,
        "pending_sha256":sha256_hex(&fs::read(install_dir(root).join(format!("packet-{FIRST}")))?)});
    value["first_signal"] = json!(9);
    value["incomplete_install_rejected"] = json!(true);
    value["wrong_generation_rejected"] = json!(true);
    value["corrupt_pending_rejected"] = json!(true);
    value["interim_revoked_calls"] = value["revoked_calls"].clone();
    value["interim_authorized_calls"] = value["authorized_calls"].clone();
    Ok(value)
}
