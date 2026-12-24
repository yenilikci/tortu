//! What more than one of the tests needs.

use std::path::{Path, PathBuf};

/// The first folder below home on the way to the records, and the rest.
pub(crate) const DATA: (&str, &str) = if cfg!(target_os = "macos") {
    ("Library", "Application Support/tortu/history")
} else {
    (".local", "share/tortu/history")
};

/// The folder with the records of a home folder.
pub(crate) fn records(home: &Path) -> PathBuf {
    home.join(DATA.0).join(DATA.1)
}
