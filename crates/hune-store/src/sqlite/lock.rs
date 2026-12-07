// SPDX-License-Identifier: MIT OR Apache-2.0
//! The lock file of the state database (26.1b): `<path>.lock`, held with `flock(LOCK_EX | LOCK_NB)` for the life of the
//! open state. One process holds it. A second process that opens the same file stops at the start.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rustix::fs::{FlockOperation, flock, fstat, stat};
use rustix::io::Errno;

/// Why the lock is not taken.
#[derive(Debug)]
pub(super) enum LockFail {
    /// Another open file description holds the lock (another process, or another open of the same process).
    Held(String),
    /// The file system has no `flock`: `store.lock_unsupported`.
    Unsupported(String),
    /// The lock file cannot be opened or written.
    Io(String),
}

/// The held lock. The descriptor stays open until the drop, and the drop releases the lock.
#[derive(Debug)]
pub(super) struct LockFile {
    file: File,
    path: PathBuf,
}

/// The name of the lock file of a database file: the path with `.lock` appended.
pub(super) fn lock_path(db: &Path) -> PathBuf {
    let mut name = db.as_os_str().to_owned();
    name.push(".lock");
    PathBuf::from(name)
}

impl LockFile {
    /// Takes the lock of the database file `db`. It does not wait.
    pub(super) fn acquire(db: &Path) -> Result<LockFile, LockFail> {
        let path = lock_path(db);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(&path)
            .map_err(|e| LockFail::Io(format!("cannot open the lock file {}: {e}", path.display())))?;
        match flock(&file, FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => {}
            Err(Errno::WOULDBLOCK) => {
                let holder = std::fs::read_to_string(&path).unwrap_or_default();
                return Err(LockFail::Held(format!(
                    "another process holds the lock file {}; the lock file says: {:?}",
                    path.display(),
                    holder.trim()
                )));
            }
            Err(e @ (Errno::NOLCK | Errno::OPNOTSUPP | Errno::INVAL)) => {
                return Err(LockFail::Unsupported(format!(
                    "store.lock_unsupported: the file system of {} has no flock ({e})",
                    path.display()
                )));
            }
            Err(e) => return Err(LockFail::Io(format!("flock failed on {}: {e}", path.display()))),
        }
        let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
        let text = format!("{} {at}\n", std::process::id());
        let mut writer = &file;
        let write = file.set_len(0).and_then(|()| writer.write_all(text.as_bytes())).and_then(|()| file.sync_all());
        write.map_err(|e| LockFail::Io(format!("cannot write the holder text of {}: {e}", path.display())))?;
        Ok(LockFile { file, path })
    }

    /// Checks that the lock file of the descriptor is still the file at the path: nobody removed it or put another
    /// file in its place. Else a second process could take a lock on the new file.
    pub(super) fn still_held(&self) -> Result<(), String> {
        let held = fstat(&self.file).map_err(|e| format!("cannot read the lock descriptor: {e}"))?;
        let at_path = stat(&self.path).map_err(|e| format!("the lock file {} is gone: {e}", self.path.display()))?;
        if held.st_ino == at_path.st_ino && held.st_dev == at_path.st_dev {
            Ok(())
        } else {
            Err(format!("the lock file {} is not the file that this process holds", self.path.display()))
        }
    }
}
