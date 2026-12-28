//! Shared lexical user-layout arithmetic used by InstallLayout and the
//! standalone desktop launcher. Ownership and safe filesystem access remain
//! with the caller; these functions do not inspect or modify the filesystem.
use std::path::{Component, Path, PathBuf};

/// The user-level suite root relative to an explicitly selected home.
pub const USER_ROOT: &str = ".soulsteads";
/// The user-level executable directory relative to the suite root.
pub const USER_BIN_DIRECTORY: &str = "bin";

pub(crate) fn config_root(home: &Path) -> Option<PathBuf> {
    if !home.is_absolute()
        || home.parent().is_none()
        || home.components().any(|part| part == Component::ParentDir)
    {
        return None;
    }
    Some(home.join(USER_ROOT))
}

pub(crate) fn bin_dir(root: &Path) -> PathBuf {
    root.join(USER_BIN_DIRECTORY)
}

/// Product names are the caller's fixed, validated product identifier.
pub(crate) fn product_dir(root: &Path, product: &str) -> PathBuf {
    root.join(product)
}
