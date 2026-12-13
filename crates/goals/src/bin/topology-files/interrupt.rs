//! Install interruption: SIGKILL, SIGTERM, rechecked pending and restart.

use super::code::{self, Layout, ROWS};
use super::data::{self, Data, Manifest};
use qoredb_goals::canonical::sha256_hex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    error::Error,
    io::{self, BufRead, BufReader, Write},
    os::unix::process::ExitStatusExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub type Result<T> = std::result::Result<T, Box<dyn Error>>;

const FIRST: usize = 5;
const SECOND: usize = 7;

#[derive(Serialize, Deserialize)]
struct Case {
    layout: String,
    lost: usize,
    skip: usize,
    manifest_sha256: String,
}

pub fn selected(layout: Layout, lost: usize, skip: usize) -> bool {
    lost == 0 && skip == 1 && matches!(layout, Layout::Scalar8 | Layout::Array8)
}

fn parse_layout(name: &str) -> Result<Layout> {
    match name {
        "Scalar8" => Ok(Layout::Scalar8),
        "Array8" => Ok(Layout::Array8),
        other => Err(format!("unknown layout {other}").into()),
    }
}

fn install_dir(dir: &Path) -> PathBuf {
    dir.join("install")
}

fn ready(mut child: std::process::Child) -> Result<std::process::Child> {
    let mut line = String::new();
    BufReader::new(child.stdout.take().ok_or("no stdout")?).read_line(&mut line)?;
    if line != "prepared\n" {
        let _ = child.kill();
        child.wait()?;
        return Err(format!("child did not prepare: {line:?}").into());
    }
    Ok(child)
}

fn spawn(dir: &Path, digest: &str) -> Result<std::process::Child> {
    let child = Command::new(std::env::current_exe()?)
        .arg("install")
        .arg(dir)
        .arg(digest)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    Ok(child)
}

fn refusal(dir: &Path, digest: &str, expected: &str) -> Result<()> {
    let result = spawn(dir, digest)?.wait_with_output()?;
    if result.status.code() != Some(1)
        || !result.stdout.is_empty()
        || !String::from_utf8_lossy(&result.stderr).contains(expected)
    {
        return Err(format!("expected rejection of {expected}").into());
    }
    Ok(())
}

pub fn exercise(
    dir: &Path,
    layout: Layout,
    lost: usize,
    skip: usize,
    manifest_bytes: &[u8],
    data: &Data,
) -> Result<Value> {
    let case = Case {
        layout: layout.name().to_string(),
        lost,
        skip,
        manifest_sha256: sha256_hex(manifest_bytes),
    };
    let bytes = serde_json::to_vec(&case)?;
    let pin = sha256_hex(&bytes);
    data::put(&dir.join("case.json"), &bytes)?;
    let manifest: Manifest = serde_json::from_slice(manifest_bytes)?;

    let mut child = ready(spawn(dir, &pin)?)?;
    child.kill()?;
    let first_signal = child.wait()?.signal();
    if first_signal != Some(9) {
        return Err(format!("first interruption was {first_signal:?}").into());
    }

    let pending = install_dir(dir).join("pending");
    verify_prefix(dir, &manifest, FIRST, lost)?;
    manifest.check(lost, FIRST, &std::fs::read(&pending)?)?;

    let pending_bytes = std::fs::read(&pending)?;
    let mut corrupt = pending_bytes.clone();
    corrupt[0] ^= 1;
    data::put(&pending, &corrupt)?;
    refusal(
        dir,
        &pin,
        &format!("packet {lost}/{FIRST} fails its manifest checksum"),
    )?;
    data::put(&pending, &pending_bytes)?;
    data::sync_dir(&install_dir(dir))?;

    let mut child = ready(spawn(dir, &pin)?)?;
    if !Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()?
        .success()
    {
        let _ = child.kill();
        child.wait()?;
        return Err("could not interrupt second install".into());
    }
    let second_signal = child.wait()?.signal();
    if second_signal != Some(15) {
        return Err(format!("second interruption was {second_signal:?}").into());
    }

    let pending2 = install_dir(dir).join("pending2");
    verify_prefix(dir, &manifest, SECOND, lost)?;
    manifest.check(lost, SECOND, &std::fs::read(&pending2)?)?;

    let installed = install_dir(dir).join("packet-3");
    let original = std::fs::read(&installed)?;
    let mut corrupt = original.clone();
    corrupt[3] ^= 1;
    data::put(&installed, &corrupt)?;
    refusal(
        dir,
        &pin,
        &format!("packet {lost}/3 fails its manifest checksum"),
    )?;
    data::put(&installed, &original)?;
    data::sync_dir(&install_dir(dir))?;

    let status = spawn(dir, &pin)?.wait()?;
    if !status.success() {
        return Err(format!("final resume failed: {status}").into());
    }
    verify_prefix(dir, &manifest, ROWS, lost)?;
    let mut digests = Vec::new();
    let mut matched = true;
    for (row, expected) in data.nodes[lost].iter().enumerate() {
        let bytes = std::fs::read(install_dir(dir).join(format!("packet-{row}")))?;
        manifest.check(lost, row, &bytes)?;
        if &bytes != expected {
            matched = false;
        }
        digests.push(sha256_hex(&bytes));
    }
    let done: Value = serde_json::from_slice(&std::fs::read(install_dir(dir).join("done.json"))?)?;
    if !matched || done["packets"] != json!(digests) {
        return Err("incomplete installation".into());
    }
    Ok(json!({
        "first_signal": first_signal,
        "second_signal": second_signal,
        "rejected_pending": true,
        "rejected_installed": true,
        "prefix_after_first": FIRST,
        "prefix_after_second": SECOND,
        "installed_digests": digests,
        "install_sha256": sha256_hex(&serde_json::to_vec(&digests)?),
        "done": done,
        "restored": matched
    }))
}

fn verify_prefix(dir: &Path, manifest: &Manifest, upto: usize, lost: usize) -> Result<()> {
    for row in 0..upto {
        let bytes = std::fs::read(install_dir(dir).join(format!("packet-{row}")))?;
        manifest
            .check(lost, row, &bytes)
            .map_err(|error| format!("prefix packet {row} failed: {error}"))?;
    }
    Ok(())
}

fn decode(
    dir: &Path,
    layout: Layout,
    lost: usize,
    skip: usize,
    manifest: &Manifest,
) -> Result<(Vec<Vec<u8>>, usize)> {
    let scheme = code::Scheme::build(layout, lost, skip);
    let eq = code::equations(layout.array());
    let known = scheme.reads();
    let op = code::operator(&eq, &code::coords(&[lost]), &known)?;
    let mut reads = Vec::with_capacity(known.len());
    for &coord in &known {
        reads.push(data::read_packet(dir, coord / ROWS, coord % ROWS)?);
    }
    let packets = op.apply(&reads);
    for (row, packet) in packets.iter().enumerate() {
        manifest.check(lost, row, packet)?;
    }
    Ok((packets, known.len()))
}

/// Child process: install recovered packets with durable pauses.
pub fn child(dir: &Path, digest: &str) -> Result<()> {
    let raw = std::fs::read(dir.join("case.json"))?;
    if sha256_hex(&raw) != digest {
        return Err("wrong install generation".into());
    }
    let case: Case = serde_json::from_slice(&raw)?;
    let manifest_bytes = std::fs::read(dir.join("manifest.json"))?;
    if sha256_hex(&manifest_bytes) != case.manifest_sha256 {
        return Err("manifest binding changed".into());
    }
    let manifest: Manifest = serde_json::from_slice(&manifest_bytes)?;
    let layout = parse_layout(&case.layout)?;
    if !selected(layout, case.lost, case.skip)
        || manifest.layout != case.layout
        || manifest.digests.len() != code::NODES
        || manifest.digests.iter().any(|r| r.len() != ROWS)
    {
        return Err("wrong repair shape".into());
    }
    let target = install_dir(dir);
    let done = target.join("done.json");
    if done.exists() {
        return verify_prefix(dir, &manifest, ROWS, case.lost);
    }
    let pending = target.join("pending");
    let pending2 = target.join("pending2");
    let phase = if pending2.exists() {
        2
    } else if pending.exists() {
        1
    } else {
        0
    };
    if phase == 0 {
        if target.exists() {
            return Err("partial install without a pending packet".into());
        }
        std::fs::create_dir(&target)?;
        data::sync_dir(dir)?;
    } else {
        let installed = if phase == 1 { FIRST } else { SECOND };
        for row in 0..installed {
            let bytes = std::fs::read(target.join(format!("packet-{row}")))?;
            manifest.check(case.lost, row, &bytes)?;
        }
        let pending_path = if phase == 1 { &pending } else { &pending2 };
        let index = if phase == 1 { FIRST } else { SECOND };
        manifest.check(case.lost, index, &std::fs::read(pending_path)?)?;
    }
    let (packets, reads) = decode(dir, layout, case.lost, case.skip, &manifest)?;
    match phase {
        0 => {
            for (row, packet) in packets.iter().enumerate().take(FIRST) {
                data::put(&target.join(format!("packet-{row}")), packet)?;
            }
            data::put(&pending, &packets[FIRST])?;
            phase_reads(dir, reads)?;
            data::sync_dir(&target)?;
            pause()
        }
        1 => {
            std::fs::rename(&pending, target.join(format!("packet-{FIRST}")))?;
            data::sync_dir(&target)?;
            for (row, packet) in packets
                .iter()
                .enumerate()
                .skip(FIRST + 1)
                .take(SECOND - FIRST - 1)
            {
                data::put(&target.join(format!("packet-{row}")), packet)?;
            }
            data::put(&pending2, &packets[SECOND])?;
            phase_reads(dir, reads)?;
            data::sync_dir(&target)?;
            pause()
        }
        _ => {
            std::fs::rename(&pending2, target.join(format!("packet-{SECOND}")))?;
            data::sync_dir(&target)?;
            for (row, packet) in packets.iter().enumerate().skip(SECOND + 1) {
                data::put(&target.join(format!("packet-{row}")), packet)?;
            }
            let mut digests = Vec::with_capacity(ROWS);
            for row in 0..ROWS {
                digests.push(sha256_hex(&std::fs::read(
                    target.join(format!("packet-{row}")),
                )?));
            }
            let done = json!({"packets": digests, "rows": ROWS, "reads_per_phase": phase_reads(dir, reads)?});
            data::put(&done_path(dir), &serde_json::to_vec(&done)?)?;
            data::sync_dir(&target)
        }
    }
}

fn done_path(dir: &Path) -> PathBuf {
    install_dir(dir).join("done.json")
}

fn phase_reads(dir: &Path, reads: usize) -> Result<Vec<usize>> {
    let path = install_dir(dir).join("reads.json");
    let mut log: Vec<usize> = if path.try_exists()? {
        serde_json::from_slice(&std::fs::read(&path)?)?
    } else {
        vec![]
    };
    log.push(reads);
    data::put(&path, &serde_json::to_vec(&log)?)?;
    Ok(log)
}

fn pause() -> Result<()> {
    println!("prepared");
    io::stdout().flush()?;
    io::stdin().read_line(&mut String::new())?;
    Err("child should have been interrupted".into())
}
