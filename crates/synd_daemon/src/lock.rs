use std::{
    fs::{self, File, OpenOptions, TryLockError},
    path::Path,
};

use crate::Result;

/// Non-blocking exclusive lock released when its file closes.
#[derive(Debug)]
pub(crate) struct FileLock {
    file: File,
}

impl FileLock {
    pub(crate) fn into_file(self) -> File {
        self.file
    }

    #[cfg(unix)]
    pub(crate) fn inherited(path: &Path) -> Result<Self> {
        use std::os::{fd::AsFd, unix::fs::MetadataExt};

        // Command passes the locked open file description as stdin across exec.
        let file = File::from(std::io::stdin().as_fd().try_clone_to_owned()?);
        let inherited = file.metadata()?;
        let expected = fs::symlink_metadata(path)?;
        if !expected.is_file()
            || inherited.dev() != expected.dev()
            || inherited.ino() != expected.ino()
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "invalid inherited startup lock",
            )
            .into());
        }
        file.try_lock().map_err(std::io::Error::from)?;
        Ok(Self { file })
    }

    pub(crate) fn try_acquire(path: &Path) -> Result<Option<Self>> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use rustix::fs::OFlags;
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits().cast_signed());
        }
        let file = options.open(path)?;
        if !file.metadata()?.is_file() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("invalid lock file: {}", path.display()),
            )
            .into());
        }
        match file.try_lock() {
            Ok(()) => Ok(Some(Self { file })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error.into()),
        }
    }
}
