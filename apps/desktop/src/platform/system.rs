use std::path::Path;

use crate::project::ProjectResult;

/// Opens an existing local file or directory with the system default application.
pub(super) fn open_path(path: &Path) -> ProjectResult<()> {
    let local_path = dunce::canonicalize(path)?;
    opener::open(local_path)?;
    Ok(())
}
