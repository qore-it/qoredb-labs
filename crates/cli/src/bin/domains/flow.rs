use super::*;
use qoredb::{DomainFlow, DomainFlowMode, DomainRepairer};
use std::{
    io,
    os::{fd::OwnedFd, unix::net::UnixStream},
    process::{Command, Stdio},
};

fn parse(mode: &str) -> Result<DomainFlowMode> {
    match mode {
        "raw" => Ok(DomainFlowMode::Raw),
        "digest" => Ok(DomainFlowMode::Digest),
        _ => Err("target reader requires raw or digest".into()),
    }
}

pub(super) fn serve(root: &Path, target: &str, mode: &str) -> Result<()> {
    parse(mode)?.serve(
        root,
        number(target)?,
        io::stdin().lock(),
        io::stdout().lock(),
    )?;
    Ok(())
}

pub(super) struct Job<'a> {
    root: &'a Path,
    mode: DomainFlowMode,
    target: usize,
    held: usize,
}

impl<'a> Job<'a> {
    pub fn new(
        store: &DomainStore,
        root: &'a Path,
        target: usize,
        held: usize,
        mode: &str,
    ) -> Result<Self> {
        if store.layout().groups != 4
            || target >= 4
            || held >= 4
            || target == held
            || store.directory_io().is_none()
        {
            return Err(
                "target reader requires four indexed groups and distinct target and held groups"
                    .into(),
            );
        }
        Ok(Self {
            root,
            mode: parse(mode)?,
            target,
            held,
        })
    }

    pub fn run(&self, repairer: &DomainRepairer, after: u64) -> Result<DomainFlow> {
        let (owner, peer) = UnixStream::pair()?;
        let mode = match self.mode {
            DomainFlowMode::Raw => "raw",
            DomainFlowMode::Digest => "digest",
        };
        let mut child = Command::new(env::current_exe()?)
            .arg("--target-reader")
            .arg(self.root)
            .arg(self.target.to_string())
            .arg(mode)
            .stdin(Stdio::from(OwnedFd::from(peer.try_clone()?)))
            .stdout(Stdio::from(OwnedFd::from(peer)))
            .spawn()?;
        let result = repairer.resume_flow(self.target, self.held, after, self.mode, owner);
        if result.is_err() {
            let _ = child.kill();
        }
        let status = child.wait()?;
        let report = result?;
        if !status.success() {
            return Err("target reader did not finish".into());
        }
        Ok(report)
    }
}
