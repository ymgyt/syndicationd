use std::{
    fmt::{self, Write as _},
    io,
    path::{Path, PathBuf},
};

use sha2::{Digest, Sha256};

use crate::{Database, Result};

/// A database and the files used to coordinate its daemon under one runtime root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instance {
    id: InstanceId,
    database: PathBuf,
    root: PathBuf,
}

impl Instance {
    pub(crate) fn resolve(database: &Database, root: PathBuf) -> Result<Self> {
        let database = canonical_database_path(database.sqlite_path())?;
        Ok(Self {
            id: InstanceId::from_canonical_path(&database),
            database,
            root,
        })
    }

    /// Stable across runtime roots for the same canonical database path.
    pub fn id(&self) -> &InstanceId {
        &self.id
    }

    pub fn database(&self) -> &Path {
        &self.database
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn endpoint(&self) -> PathBuf {
        self.root.join(format!("api-{}.sock", self.id))
    }

    /// The registry has one event cursor per database, regardless of socket location.
    #[cfg(unix)]
    pub(crate) fn database_lock(&self) -> PathBuf {
        self.database
            .with_file_name(format!(".synd-{}.lock", self.id))
    }

    pub fn startup_lock(&self) -> PathBuf {
        self.root.join(format!("api-{}.lock", self.id))
    }

    pub fn claim(&self) -> PathBuf {
        self.root.join(format!("api-{}.claim.json", self.id))
    }

    pub fn claim_lock(&self) -> PathBuf {
        self.root.join(format!("api-{}.claim.lock", self.id))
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

/// File-name-safe identifier derived from the canonical database path.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct InstanceId(String);

impl InstanceId {
    fn from_canonical_path(database: &Path) -> Self {
        let digest = Sha256::digest(database.as_os_str().as_encoded_bytes());
        let mut id = String::with_capacity(32);
        // Existing sockets, locks and claims use the first 128 bits.
        for byte in &digest[..16] {
            write!(id, "{byte:02x}").expect("writing to a String cannot fail");
        }
        Self(id)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for InstanceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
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

            let instance =
                Instance::resolve(&Database::sqlite(&db), tmp.path().to_owned()).unwrap();

            assert_eq!(instance.database(), db.canonicalize().unwrap());
            assert_eq!(instance.id().as_str().len(), 32);
        }
    }

    mod missing_database {
        use super::*;

        #[test]
        fn keeps_the_same_instance_when_missing_database_directories_are_created() {
            let tmp = tempfile::tempdir().unwrap();
            let db = tmp.path().join("data/syndicationd/synd.db");

            let instance =
                Instance::resolve(&Database::sqlite(&db), tmp.path().to_owned()).unwrap();

            assert_eq!(
                instance.database(),
                tmp.path()
                    .canonicalize()
                    .unwrap()
                    .join("data/syndicationd/synd.db")
            );
            std::fs::create_dir_all(db.parent().unwrap()).unwrap();
            std::fs::write(&db, "").unwrap();
            let existing =
                Instance::resolve(&Database::sqlite(&db), tmp.path().to_owned()).unwrap();
            assert_eq!(instance, existing);
        }
    }

    mod resolver {
        use super::*;

        #[test]
        fn uses_explicit_root() {
            let tmp = tempfile::tempdir().unwrap();
            let db = tmp.path().join("synd.db");
            let root = tmp.path().join("runtime");
            let instance = Instance::resolve(&Database::sqlite(&db), root.clone()).unwrap();

            assert_eq!(instance.root(), &root);
            assert_eq!(
                instance.database(),
                tmp.path().canonicalize().unwrap().join("synd.db")
            );
            assert_eq!(
                instance.endpoint(),
                root.join(format!("api-{}.sock", instance.id()))
            );
            assert_eq!(
                instance.startup_lock(),
                root.join(format!("api-{}.lock", instance.id()))
            );
            assert_eq!(
                instance.claim(),
                root.join(format!("api-{}.claim.json", instance.id()))
            );
            assert_eq!(
                instance.claim_lock(),
                root.join(format!("api-{}.claim.lock", instance.id()))
            );
        }
    }
}
