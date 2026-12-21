//! Search paths for assets shipped beside the executable or in an app bundle.

use std::path::{Path, PathBuf};

/// Returns directories in order of increasing priority.
pub fn for_installation(name: &str, start: &Path) -> impl DoubleEndedIterator<Item = PathBuf> {
    let executable = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf));
    #[cfg(target_os = "macos")]
    let bundled = executable
        .as_deref()
        .filter(|directory| directory.ends_with("Contents/MacOS"))
        .and_then(Path::parent)
        .map(|contents| contents.join("Resources").join(name));
    #[cfg(not(target_os = "macos"))]
    let bundled = None;
    let user = crate::session::session_dir()
        .and_then(|path| path.parent().map(|parent| parent.join(name)));
    [
        bundled,
        executable.map(|directory| directory.join(name)),
        Some(start.join(name)),
        user,
    ]
    .into_iter()
    .flatten()
}
