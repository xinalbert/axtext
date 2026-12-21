//! Search paths for assets shipped with axtext.

use std::path::{Path, PathBuf};

/// Returns directories in order of increasing priority.
pub fn for_installation(name: &str, start: &Path) -> impl DoubleEndedIterator<Item = PathBuf> {
    let executable = std::env::current_exe().ok();
    #[cfg(target_os = "macos")]
    let bundled = executable
        .as_deref()
        .and_then(macos_bundle_resources)
        .map(|resources| resources.join(name));
    #[cfg(not(target_os = "macos"))]
    let bundled = None;
    #[cfg(target_os = "linux")]
    let system = Some(Path::new("/usr/share/axtext").join(name));
    #[cfg(not(target_os = "linux"))]
    let system = None;
    let user = crate::session::session_dir()
        .and_then(|path| path.parent().map(|parent| parent.join(name)));
    [
        system,
        bundled,
        executable
            .as_deref()
            .and_then(Path::parent)
            .map(|directory| directory.join(name)),
        Some(start.join(name)),
        user,
    ]
    .into_iter()
    .flatten()
}

#[cfg(target_os = "macos")]
pub fn macos_bundle_resources(executable: &Path) -> Option<PathBuf> {
    executable
        .parent()
        .filter(|directory| directory.ends_with("Contents/MacOS"))
        .and_then(Path::parent)
        .map(|contents| contents.join("Resources"))
}
