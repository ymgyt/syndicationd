use crate::{Instance, Result, lock::FileLock};

/// Serializes client decisions to start or replace a daemon.
#[derive(Debug)]
pub(crate) struct StartupLock {
    lock: FileLock,
}

impl StartupLock {
    pub(crate) fn into_stdio(self) -> std::process::Stdio {
        self.lock.into_file().into()
    }

    #[cfg(unix)]
    pub(crate) fn for_server(instance: &Instance, inherited: bool) -> Result<Self> {
        if inherited {
            return Ok(Self {
                lock: FileLock::inherited(&instance.startup_lock())?,
            });
        }
        Self::try_acquire(instance)?.ok_or_else(|| crate::Error::StartupInProgress {
            path: instance.startup_lock(),
        })
    }

    #[cfg(unix)]
    pub(crate) fn release(self) -> Result<()> {
        // An inherited lock still has a descriptor on stdin.
        self.lock.into_file().unlock()?;
        Ok(())
    }

    pub(crate) fn try_acquire(instance: &Instance) -> Result<Option<Self>> {
        Ok(FileLock::try_acquire(&instance.startup_lock())?.map(|lock| Self { lock }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Database;

    mod lock {
        use super::*;
        use core::assert_matches;

        #[test]
        fn creates_parent_dir() {
            let tmp = tempfile::tempdir().unwrap();
            let instance = Instance::resolve(
                &Database::sqlite(tmp.path().join("synd.db")),
                tmp.path().join("runtime"),
            )
            .unwrap();

            let acquisition = StartupLock::try_acquire(&instance).unwrap();

            assert_matches!(acquisition, Some(_));
            assert!(instance.startup_lock().exists());
        }

        #[cfg(unix)]
        #[test]
        fn holds_lock_until_drop() {
            let tmp = tempfile::tempdir().unwrap();
            let instance = Instance::resolve(
                &Database::sqlite(tmp.path().join("synd.db")),
                tmp.path().to_owned(),
            )
            .unwrap();

            let first = StartupLock::try_acquire(&instance).unwrap();
            assert_matches!(first, Some(_));
            assert_matches!(StartupLock::try_acquire(&instance).unwrap(), None);

            drop(first);
            assert_matches!(StartupLock::try_acquire(&instance).unwrap(), Some(_));
        }
    }
}
