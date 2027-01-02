use std::path::{Path, PathBuf};

/// Database served by a local daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Database {
    Sqlite { path: PathBuf },
}

impl Database {
    pub fn sqlite(path: impl Into<PathBuf>) -> Self {
        Self::Sqlite { path: path.into() }
    }

    pub fn sqlite_path(&self) -> &Path {
        match self {
            Self::Sqlite { path } => path,
        }
    }
}
