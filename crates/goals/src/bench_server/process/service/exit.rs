//! Exit, kill and drop observation of one serving child.

use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::os::unix::process::ExitStatusExt;
use std::process::ExitStatus;
use std::time::{Duration, Instant};

use qoredb_goals::GoalError;

use super::Service;

impl Service {
    /// Waits for a graceful exit. Returns `None` when it had to be killed.
    pub fn await_exit(&mut self, timeout: Duration) -> Result<Option<ExitStatus>, GoalError> {
        if self.exited {
            return Ok(None);
        }
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(status) = self.child.try_wait()? {
                self.exited = true;
                return Ok(Some(status));
            }
            if Instant::now() >= deadline {
                self.kill()?;
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// True when the process was still running and is now dead.
    pub fn kill(&mut self) -> Result<bool, GoalError> {
        if self.exited {
            return Ok(false);
        }
        if self.child.try_wait()?.is_some() {
            self.exited = true;
            return Ok(false);
        }
        self.child.kill()?;
        let status = self.child.wait()?;
        self.exited = true;
        Ok(status.signal() == Some(9))
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        if !self.exited {
            let _ = self.child.kill();
            let _ = self.child.wait();
            self.exited = true;
        }
        if let Ok(meta) = self.socket.symlink_metadata()
            && meta.file_type().is_socket()
            && self.identity == (meta.dev(), meta.ino())
        {
            let _ = std::fs::remove_file(&self.socket);
        }
    }
}

pub(super) fn terminate(child: &mut std::process::Child) {
    let _ = child.kill();
    let _ = child.wait();
}
