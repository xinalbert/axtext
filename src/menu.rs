//! Commands shared by the native and in-window menus.

use crate::cmd::Cmd;
use crate::ui::file_actions::FileAction;

#[cfg(target_os = "macos")]
pub(crate) mod macos;

pub(crate) const GROUPS: &[(&str, &[Cmd])] = &[
    (
        "menu-file",
        &[
            Cmd::New,
            Cmd::Open,
            Cmd::OpenFolder(None),
            Cmd::Save,
            Cmd::SaveAs,
            Cmd::SaveAll,
            Cmd::Reload,
            Cmd::FileFormat,
            Cmd::Close,
            Cmd::CloseAll,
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
            Cmd::RemoveBidiControls,
            Cmd::SelectAll,
            Cmd::Find,
            Cmd::FindInFiles,
            Cmd::Replace,
            Cmd::GotoLine,
            Cmd::FileAction(FileAction::Open),
            Cmd::FileAction(FileAction::OpenSide),
            Cmd::FileAction(FileAction::OpenExternal),
            Cmd::FileAction(FileAction::Reveal),
            Cmd::FileAction(FileAction::CopyPath),
            Cmd::FileAction(FileAction::CopyRelativePath),
            Cmd::FileAction(FileAction::Rename),
            Cmd::FileAction(FileAction::Trash),
            Cmd::FileAction(FileAction::RemoveRoot),
        ],
    ),
    (
        "menu-view",
        &[
            Cmd::CommandPalette,
            Cmd::PrevFile,
            Cmd::NextFile,
            Cmd::SplitRight,
            Cmd::SplitDown,
            Cmd::FocusOtherPane,
            Cmd::CloseSplit,
            Cmd::ToggleSideBar,
            Cmd::ShowGit,
            Cmd::ToggleMinimap,
            Cmd::ToggleCodeOutline,
            Cmd::ToggleOutlineFollow,
            Cmd::ToggleRulers,
            Cmd::ToggleWordWrap,
            Cmd::ToggleWhitespace,
            Cmd::SelectWhitespace,
            Cmd::ToggleLineEndings,
            Cmd::ToggleControlCharacters,
            Cmd::ToggleIndentGuides,
            Cmd::ToggleReadOnly,
            Cmd::ToggleTheme,
            Cmd::SelectLanguage,
            Cmd::FontLarger,
            Cmd::FontSmaller,
            Cmd::FontReset,
        ],
    ),
];
