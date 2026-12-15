//! A private directory that holds only this benchmark's socket files.
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};

use qoredb_goals::GoalError;

const MAX_SOCKET_BYTES: usize = 107;

pub struct SocketDir {
    path: PathBuf,
}

impl SocketDir {
    pub fn create(work: &Path) -> Result<Self, GoalError> {
        let path = work.join("sockets");
        let mut builder = std::fs::DirBuilder::new();
        builder.mode(0o700);
        builder.create(&path).map_err(|error| {
            GoalError::Invalid(format!("cannot create the socket directory: {error}"))
        })?;
        let metadata = std::fs::metadata(&path)?;
        if metadata.mode() & 0o777 != 0o700 {
            return Err(GoalError::Invalid(
                "the socket directory must have mode 0700".into(),
            ));
        }
        if let Some(uid) = current_uid()
            && metadata.uid() != uid
        {
            return Err(GoalError::Invalid(
                "the socket directory must belong to the current user".into(),
            ));
        }
        Ok(Self { path })
    }

    pub fn socket(&self, name: &str) -> Result<PathBuf, GoalError> {
        let path = self.path.join(format!("{name}.sock"));
        let bytes = std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str()).len();
        if bytes > MAX_SOCKET_BYTES {
            return Err(GoalError::Invalid(format!(
                "socket path is {bytes} bytes; a Unix socket path must be at most {MAX_SOCKET_BYTES}: {}",
                path.display()
            )));
        }
        Ok(path)
    }

    #[cfg(test)]
    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }
}

impl Drop for SocketDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir(&self.path);
    }
}

fn current_uid() -> Option<u32> {
    std::fs::metadata("/proc/self").ok().map(|meta| meta.uid())
}
