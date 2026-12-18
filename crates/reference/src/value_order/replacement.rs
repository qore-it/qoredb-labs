use super::*;
use qoredb_goals::order::value::Replacement;
use std::os::unix::fs::FileExt;

fn duplicate(src: &File, dst: &File) -> Result<bool> {
    #[cfg(not(any(target_arch = "sparc", target_arch = "sparc64")))]
    match rustix::fs::ioctl_ficlone(dst, src) {
        Ok(()) => return Ok(true),
        Err(rustix::io::Errno::OPNOTSUPP | rustix::io::Errno::NOTTY) => {}
        Err(e) => return Err(e.to_string()),
    }
    io(std::io::copy(&mut &*src, &mut &*dst))?;
    Ok(false)
}

pub(super) fn patch(dir: &Path, b: &Bundle, reader: &Archive) -> Result<Replacement> {
    let original = &b.packs[0];
    let mut damaged = original.clone();
    damaged[0] ^= 1;
    let path = dir.join("damaged");
    save(&path, &damaged)?;
    let src = io(File::open(&path))?;
    let target = dir.join("repaired");
    let start = Instant::now();
    let dst = io(File::create_new(&target))?;
    let cloned = duplicate(&src, &dst)?;
    let page = checked(reader.recover_page(0, 0))?;
    io(dst.write_all_at(&page, 0))?;
    io(dst.sync_all())?;
    drop(dst);
    sync(dir)?;
    let repaired = io(fs::read(&target))?;
    if repaired != *original || io(fs::read(&path))? != damaged {
        return Err("repair damaged the retained source".into());
    }
    let elapsed_ns = ns(start);
    let written = page.len() as u64 + if cloned { 0 } else { original.len() as u64 };
    Ok(Replacement {
        damaged_sha256: sha(&damaged),
        repaired_sha256: sha(&repaired),
        cloned,
        written,
        checked: repaired.len() as u64,
        elapsed_ns,
    })
}
