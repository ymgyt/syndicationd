use std::{
    fmt, io,
    path::{Path, PathBuf},
};

use sha2::{Digest, Sha256};

use crate::{Database, error::Result};

/// Identifies a daemon instance by its canonical SQLite database path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Instance {
    canonical_database_path: PathBuf,
    id: InstanceId,
}

impl Instance {
    pub(crate) fn from_database(database: &Database) -> Result<Self> {
        let canonical_database_path = canonical_database_path(database.sqlite_path())?;
        let id = InstanceId::from_path(&canonical_database_path);

        Ok(Self {
            canonical_database_path,
            id,
        })
    }

    pub(crate) fn canonical_database_path(&self) -> &Path {
        &self.canonical_database_path
    }

    pub(crate) fn id(&self) -> &InstanceId {
        &self.id
    }
}

/// A stable, file-name-safe identifier derived from a `Instance`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct InstanceId(String);

impl InstanceId {
    fn from_path(path: &Path) -> Self {
        let digest = Sha256::digest(path.as_os_str().as_encoded_bytes());
        Self(hex_prefix(&digest, 32))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for InstanceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

fn canonical_database_path(path: &Path) -> Result<PathBuf> {
    // Status queries need the same instance ID before the daemon creates the database directory.
    let mut ancestor = std::path::absolute(path)?;
    let mut missing = Vec::new();
    loop {
        match ancestor.canonicalize() {
            Ok(mut canonical) => {
                canonical.extend(missing.into_iter().rev());
                return Ok(canonical);
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                let Some(name) = ancestor.file_name() else {
                    return Err(err.into());
                };
                missing.push(name.to_owned());
                ancestor.pop();
            }
            Err(err) => return Err(err.into()),
        }
    }
}

fn hex_prefix(bytes: &[u8], chars: usize) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";

    let mut out = String::with_capacity(chars);
    for byte in bytes {
        if out.len() == chars {
            break;
        }
        out.push(HEX[(byte >> 4) as usize] as char);
        if out.len() == chars {
            break;
        }
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    mod existing_database {
        use super::*;

        #[test]
        fn canonicalizes_path() {
            let tmp = tempfile::tempdir().unwrap();
            let db = tmp.path().join("synd.db");
            std::fs::write(&db, "").unwrap();

            let instance = Instance::from_database(&Database::sqlite(&db)).unwrap();

            assert_eq!(
                instance.canonical_database_path(),
                db.canonicalize().unwrap()
            );
            assert_eq!(instance.id().as_str().len(), 32);
        }
    }

    mod missing_database {
        use super::*;

        #[test]
        fn keeps_the_same_instance_when_missing_database_directories_are_created() {
            let tmp = tempfile::tempdir().unwrap();
            let db = tmp.path().join("data/syndicationd/synd.db");

            let instance = Instance::from_database(&Database::sqlite(&db)).unwrap();

            assert_eq!(
                instance.canonical_database_path(),
                tmp.path()
                    .canonicalize()
                    .unwrap()
                    .join("data/syndicationd/synd.db")
            );
            std::fs::create_dir_all(db.parent().unwrap()).unwrap();
            std::fs::write(&db, "").unwrap();
            let existing = Instance::from_database(&Database::sqlite(&db)).unwrap();
            assert_eq!(instance, existing);
        }
    }
}
