use crate::store::Result;
use serde_json::Value;
use std::io::{BufRead, BufReader, Read};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub(super) fn group_command(args: &[&str]) -> Result<Child> {
    Ok(Command::new(std::env::current_exe()?)
        .args(args)
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?)
}

pub(super) fn kill_group(pid: u32) -> Result<()> {
    let status = Command::new("kill")
        .arg("-9")
        .arg("--")
        .arg(format!("-{pid}"))
        .status()?;
    if !status.success() {
        return Err(format!("kill -9 -{pid} failed").into());
    }
    Ok(())
}

pub(super) fn wait_gone(pids: &[u64; 2]) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if pids
            .iter()
            .all(|pid| !Path::new(&format!("/proc/{pid}")).exists())
        {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Err("a publisher-owned process survived its group kill".into())
}

pub(super) fn drain(mut pipe: impl Read) -> Result<String> {
    let mut text = String::new();
    pipe.read_to_string(&mut text)?;
    Ok(text)
}

pub(super) fn boundary(child: &mut Child, stderr: &mut impl Read) -> Result<[u64; 2]> {
    let stdout = child.stdout.take().ok_or("publisher stdout")?;
    for line in BufReader::new(stdout).lines() {
        let value: Value = serde_json::from_str(&line?)?;
        if value["event"] == "boundary" {
            return Ok(serde_json::from_value(value["owners"].clone())?);
        }
    }
    Err(format!("publisher exited before its boundary: {}", drain(stderr)?).into())
}
