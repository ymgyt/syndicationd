use std::path::{Path, PathBuf};

use crate::instance::RuntimeInstanceId;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UdsEndpoint {
    path: PathBuf,
}

impl UdsEndpoint {
    pub(crate) fn from_instance_id(root_dir: &Path, instance_id: &RuntimeInstanceId) -> Self {
        Self {
            path: root_dir.join(format!("api-{instance_id}.sock")),
        }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}
