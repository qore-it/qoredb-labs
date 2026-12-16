//! Probe the work filesystem without consulting the operator.
use super::{Capability, Result, Run, ensure, invalid};
use std::fs::{File, OpenOptions};
use std::path::Path;

pub(super) fn capability(run: &Run<'_>) -> Result<Capability> {
    let dir = Path::new(&run.session.work).join("reflink-probe");
    std::fs::create_dir(&dir)?;
    let probe = probe_in(&dir);
    let removed = std::fs::remove_dir_all(&dir);
    let capability = probe?;
    removed?;
    Ok(capability)
}

fn probe_in(dir: &Path) -> Result<Capability> {
    let source = dir.join("source.bin");
    let clone = dir.join("clone.bin");
    std::fs::write(&source, b"qoredb private clone capability probe\n")?;
    let original = File::open(&source)?;
    let target = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&clone)?;
    let cloned = clone_onto(&target, &original)?;
    if !cloned {
        ensure(
            std::fs::metadata(&clone)?.len() == 0,
            "a refused clone probe left bytes in the empty file",
        )?;
        return Ok(Capability::Fallback);
    }
    ensure(
        std::fs::read(&clone)? == std::fs::read(&source)?,
        "the clone probe produced different bytes",
    )?;
    Ok(Capability::Clone)
}

/// True when the kernel cloned `src` onto the empty writable file `dst`.
fn clone_onto(dst: &File, src: &File) -> Result<bool> {
    #[cfg(all(
        target_os = "linux",
        not(any(target_arch = "sparc", target_arch = "sparc64"))
    ))]
    let attempt = || rustix::fs::ioctl_ficlone(dst, src);
    #[cfg(any(
        not(target_os = "linux"),
        target_arch = "sparc",
        target_arch = "sparc64"
    ))]
    let attempt = || {
        let _ = (dst, src);
        Err(rustix::io::Errno::OPNOTSUPP)
    };
    match attempt() {
        Ok(()) => Ok(true),
        Err(rustix::io::Errno::OPNOTSUPP | rustix::io::Errno::NOTTY) => Ok(false),
        Err(error) => Err(invalid(&format!(
            "the independent clone probe failed: {error}"
        ))),
    }
}
