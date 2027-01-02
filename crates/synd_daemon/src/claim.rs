use std::{
    fs::{self, File, TryLockError},
    io::{self, ErrorKind},
    os::unix::fs::MetadataExt,
    path::PathBuf,
};

use rustix::fs::{Mode, OFlags, open};
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::{Error, Instance, Result, lock::FileLock};

/// Local process information for status reporting, independent of the HTTP API.
#[derive(Serialize, Deserialize)]
pub(crate) struct DaemonClaim {
    pid: u32,
    runtime_instance_id: String,
}

impl DaemonClaim {
    fn matches(&self, instance: &Instance) -> bool {
        self.runtime_instance_id == instance.id().as_str()
    }
}

/// A validated PID and the open record that identifies this server generation.
/// Keeping the descriptor open prevents inode reuse even if a PID is recycled.
pub(crate) struct PidRecord {
    pid: u32,
    _file: File,
    device: u64,
    inode: u64,
}

impl PidRecord {
    pub(crate) fn open(instance: &Instance) -> Result<Option<Self>> {
        let Some(file) = DaemonClaimLock::locked_file(&instance.claim())? else {
            return Ok(None);
        };
        let claim: DaemonClaim = serde_json::from_reader(&file)?;
        if !claim.matches(instance) || claim.pid == 0 {
            return Err(io::Error::new(ErrorKind::InvalidData, "invalid daemon PID record").into());
        }
        let metadata = file.metadata()?;
        Ok(Some(Self {
            pid: claim.pid,
            _file: file,
            device: metadata.dev(),
            inode: metadata.ino(),
        }))
    }

    pub(crate) fn pid(&self) -> u32 {
        self.pid
    }
}

impl PartialEq for PidRecord {
    fn eq(&self, other: &Self) -> bool {
        self.device == other.device && self.inode == other.inode
    }
}

/// Owns the database across runtime roots and publishes the PID in this root.
#[derive(Debug)]
pub(crate) struct DaemonClaimOwner {
    path: PathBuf,
    _record: File,
    _database_lock: FileLock,
    _lock: DaemonClaimLock,
}

impl DaemonClaimOwner {
    pub(crate) fn create(instance: &Instance) -> Result<Self> {
        let lock = DaemonClaimLock::try_acquire(instance)?.ok_or_else(|| {
            Error::DaemonClaimLockAlreadyHeld {
                path: instance.claim_lock(),
            }
        })?;
        // Claim the database before publishing a PID or starting migrations.
        let database_lock = FileLock::try_acquire(&instance.database_lock())?.ok_or_else(|| {
            Error::DatabaseAlreadyServed {
                database: instance.database().to_owned(),
            }
        })?;
        let path = instance.claim();
        let tmp = path.with_extension("json.tmp");
        // The singleton lock excludes concurrent publishers.
        match fs::remove_file(&tmp) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let record = File::create_new(&tmp)?;
        record.lock()?;
        let claim = DaemonClaim {
            pid: std::process::id(),
            runtime_instance_id: instance.id().to_string(),
        };
        serde_json::to_writer(&record, &claim)?;
        fs::rename(tmp, &path)?;
        Ok(Self {
            path,
            _record: record,
            _database_lock: database_lock,
            _lock: lock,
        })
    }
}

impl Drop for DaemonClaimOwner {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_file(&self.path)
            && error.kind() != ErrorKind::NotFound
        {
            warn!(daemon_claim = %self.path.display(), %error, "Failed to remove daemon claim");
        }
    }
}

/// Exclusive ownership of one instance's claim file.
#[derive(Debug)]
pub(crate) struct DaemonClaimLock {
    _lock: FileLock,
}

impl DaemonClaimLock {
    // Readers must not create directories, follow links or wait on a FIFO.
    fn locked_file(path: &std::path::Path) -> Result<Option<File>> {
        let flags = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let file = match open(path, flags, Mode::empty()).map_err(io::Error::from) {
            Ok(fd) => File::from(fd),
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        if !file.metadata()?.is_file() {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                format!("daemon file is not a regular file: {}", path.display()),
            )
            .into());
        }
        match file.try_lock_shared() {
            Ok(()) => Ok(None),
            Err(TryLockError::WouldBlock) => Ok(Some(file)),
            Err(TryLockError::Error(error)) => Err(error.into()),
        }
    }

    fn try_acquire(instance: &Instance) -> Result<Option<Self>> {
        Ok(FileLock::try_acquire(&instance.claim_lock())?.map(|lock| Self { _lock: lock }))
    }

    pub(crate) fn is_held(instance: &Instance) -> Result<bool> {
        Ok(Self::locked_file(&instance.claim_lock())?.is_some())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::{Database, instance::Instance};

    use super::{DaemonClaim, DaemonClaimLock, DaemonClaimOwner, PidRecord};

    mod claim_lock {
        use super::*;
        use core::assert_matches;

        #[test]
        fn reports_contention() {
            let tmp = tempfile::tempdir().unwrap();
            let instance = instance(tmp.path());
            let first = DaemonClaimLock::try_acquire(&instance).unwrap();
            let second = DaemonClaimLock::try_acquire(&instance).unwrap();

            assert_matches!(first, Some(_));
            assert_matches!(second, None);
        }
    }

    mod owner {
        use super::*;
        use core::assert_matches;

        #[test]
        fn excludes_other_runtime_roots_until_the_database_is_released() {
            let tmp = tempfile::tempdir().unwrap();
            let database = Database::sqlite(tmp.path().join("synd.db"));
            let first = Instance::resolve(&database, tmp.path().join("first")).unwrap();
            let second = Instance::resolve(&database, tmp.path().join("second")).unwrap();

            let owner = DaemonClaimOwner::create(&first).unwrap();
            assert_matches!(
                DaemonClaimOwner::create(&second),
                Err(crate::Error::DatabaseAlreadyServed { .. })
            );
            assert!(!second.claim().exists());

            drop(owner);
            let _successor = DaemonClaimOwner::create(&second).unwrap();
        }

        #[test]
        fn writes_claim_and_holds_lock_until_drop() {
            let tmp = tempfile::tempdir().unwrap();
            let instance = instance(tmp.path());

            {
                let _owner = DaemonClaimOwner::create(&instance).unwrap();
                let claim = PidRecord::open(&instance)
                    .unwrap()
                    .expect("daemon claim should exist while owner is live");
                assert_eq!(claim.pid(), std::process::id());

                let lock = DaemonClaimLock::try_acquire(&instance).unwrap();
                assert_matches!(lock, None);
            }

            assert!(PidRecord::open(&instance).unwrap().is_none());
            let lock = DaemonClaimLock::try_acquire(&instance).unwrap();
            assert_matches!(lock, Some(_));
        }
    }

    mod claim {
        use super::*;

        #[test]
        fn validates_matching_instance() {
            let tmp = tempfile::tempdir().unwrap();
            let instance = instance(tmp.path());
            let claim = DaemonClaim {
                pid: 1,
                runtime_instance_id: instance.id().to_string(),
            };

            assert!(claim.matches(&instance));
        }

        #[test]
        fn rejects_mismatched_instance() {
            let tmp = tempfile::tempdir().unwrap();
            let instance = instance(tmp.path());
            let claim = DaemonClaim {
                pid: 1,
                runtime_instance_id: "other".to_owned(),
            };

            assert!(!claim.matches(&instance));
        }
    }

    fn instance(root: &Path) -> Instance {
        let db = root.join("synd.db");
        Instance::resolve(&Database::sqlite(db), root.join("runtime")).unwrap()
    }
}
