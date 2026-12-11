mod correlate;
mod load;
pub mod pressure;
pub mod report;
mod trace;

use std::fs::File;
use std::io::Read;
use std::path::Path;

pub type Result<T> = std::result::Result<T, String>;

fn read_text(path: &Path, cap: u64) -> Result<String> {
    let expected = std::fs::metadata(path).map_err(|err| format!("{}: {err}", path.display()))?;
    if !expected.is_file() || expected.len() > cap {
        return Err(format!(
            "expected regular file up to {cap} bytes: {}",
            path.display()
        ));
    }
    let file = File::open(path).map_err(|err| format!("{}: {err}", path.display()))?;
    let meta = file
        .metadata()
        .map_err(|err| format!("{}: {err}", path.display()))?;
    if !meta.is_file() || meta.len() > cap {
        return Err(format!(
            "expected regular file up to {cap} bytes: {}",
            path.display()
        ));
    }
    let mut contents = String::new();
    file.take(cap + 1)
        .read_to_string(&mut contents)
        .map_err(|err| format!("{}: {err}", path.display()))?;
    if contents.len() as u64 > cap {
        return Err(format!("input exceeded {cap} bytes: {}", path.display()));
    }
    Ok(contents)
}
