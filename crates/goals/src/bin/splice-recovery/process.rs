//! Publisher process control: one group, a commanded boundary and SIGKILL.

use crate::store::Result;
use serde_json::Value;
use std::io::{BufRead, BufReader, Read};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub fn group_command(args: &[&str]) -> Result<Child> {
    Ok(Command::new(std::env::current_exe()?)
        .args(args)
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?)
}

pub fn kill_group(pid: u32) -> Result<()> {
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

pub fn wait_gone(pid: u32) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if !Path::new(&format!("/proc/{pid}")).exists() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Err("the publisher group survived its SIGKILL".into())
}

pub fn drain(mut pipe: impl Read) -> Result<String> {
    let mut text = String::new();
    pipe.read_to_string(&mut text)?;
    Ok(text)
}

pub fn boundary(child: &mut Child, stderr: &mut impl Read) -> Result<Value> {
    let stdout = child.stdout.take().ok_or("publisher stdout")?;
    for line in BufReader::new(stdout).lines() {
        let value: Value = serde_json::from_str(&line?)?;
        if value["event"] == "boundary" {
            return Ok(value);
        }
    }
    Err(format!("publisher exited before its boundary: {}", drain(stderr)?).into())
}
