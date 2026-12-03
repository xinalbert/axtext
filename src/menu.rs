//! Commands shared by the native and in-window menus.

use crate::cmd::Cmd;

#[cfg(target_os = "macos")]
pub(crate) mod macos;

pub(crate) const GROUPS: &[(&str, &[Cmd])] = &[
    (
        "File",
        &[
            Cmd::New,
            Cmd::Open,
            Cmd::OpenFolder(String::new()),
            Cmd::Save,
            Cmd::SaveAs,
            Cmd::SaveAll,
            Cmd::Reload,
            Cmd::FileFormat,
            Cmd::Close,
            Cmd::Quit,
        ],
    ),
    (
        "Edit",
        &[
            Cmd::Undo,
            Cmd::Redo,
            Cmd::Cut,
            Cmd::Copy,
            Cmd::RequestPaste,
            Cmd::SelectAll,
            Cmd::Find,
            Cmd::Replace,
            Cmd::GotoLine,
        ],
    ),
    (
        "View",
        &[
            Cmd::CommandPalette,
            Cmd::ToggleSideBar,
            Cmd::ToggleMinimap,
            Cmd::ToggleWordWrap,
            Cmd::ToggleWhitespace,
            Cmd::ToggleIndentGuides,
            Cmd::ToggleReadOnly,
            Cmd::ToggleTheme,
            Cmd::FontLarger,
            Cmd::FontSmaller,
        ],
    ),
];
