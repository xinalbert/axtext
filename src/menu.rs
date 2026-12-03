//! Commands shared by the native and in-window menus.

use crate::cmd::Cmd;

#[cfg(target_os = "macos")]
pub(crate) mod macos;

pub(crate) const GROUPS: &[(&str, &[Cmd])] = &[
    (
        "menu-file",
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
            Cmd::MoveToNewWindow,
            Cmd::CloseWindow,
            Cmd::OpenSettings,
            Cmd::Quit,
        ],
    ),
    (
        "menu-edit",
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
        "menu-view",
        &[
            Cmd::CommandPalette,
            Cmd::SplitRight,
            Cmd::SplitDown,
            Cmd::FocusOtherPane,
            Cmd::CloseSplit,
            Cmd::ToggleSideBar,
            Cmd::ToggleMinimap,
            Cmd::ToggleRulers,
            Cmd::ToggleWordWrap,
            Cmd::ToggleWhitespace,
            Cmd::ToggleIndentGuides,
            Cmd::ToggleReadOnly,
            Cmd::ToggleTheme,
            Cmd::SelectLanguage,
            Cmd::FontLarger,
            Cmd::FontSmaller,
        ],
    ),
];
