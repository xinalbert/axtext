//! Menu groups and command states shared by native and in-window menus.

use crate::buffer::LineTool;
use crate::cmd::Cmd::{self, *};
use crate::ui::{file_actions::FileAction as BrowserAction, App};
use std::borrow::Cow;

#[cfg(target_os = "macos")]
pub(crate) mod macos;

pub(crate) enum Entry {
    Command(Cmd),
    Separator,
    Submenu(&'static str, &'static [Cmd]),
    PluginCommands,
}

use Entry::{Command, PluginCommands, Separator, Submenu};

pub(crate) const GROUPS: &[(&str, &[Entry])] = &[
    (
        "menu-file",
        &[
            Command(New),
            Command(Open),
            Command(OpenFolder(None)),
            Separator,
            Command(Save),
            Command(SaveAs),
            Command(SaveAll),
            Command(Reload),
            Separator,
            Command(CompareFiles),
            Command(FileFormat),
            Command(ToggleReadOnly),
            Submenu(
                "menu-file-browser",
                &[
                    FileAction(BrowserAction::Open),
                    FileAction(BrowserAction::OpenSide),
                    FileAction(BrowserAction::OpenExternal),
                    FileAction(BrowserAction::Reveal),
                    FileAction(BrowserAction::CopyPath),
                    FileAction(BrowserAction::CopyRelativePath),
                    FileAction(BrowserAction::Rename),
                    FileAction(BrowserAction::Trash),
                    FileAction(BrowserAction::RemoveRoot),
                ],
            ),
            Separator,
            Command(Close),
            Command(CloseAll),
            Command(OpenSettings),
            Command(Quit),
        ],
    ),
    (
        "menu-edit",
        &[
            Command(Undo),
            Command(Redo),
            Separator,
            Command(Cut),
            Command(Copy),
            Command(RequestPaste),
            Separator,
            Command(SelectAll),
        ],
    ),
    (
        "menu-search",
        &[
            Command(Find),
            Command(Replace),
            Command(FindInFiles),
            Command(FindInLargeFile),
            Separator,
            Command(GotoLine),
        ],
    ),
    (
        "menu-view",
        &[
            Command(CommandPalette),
            Separator,
            Command(ToggleWordWrap),
            Command(ToggleRulers),
            Command(ToggleTablePreview),
            Submenu(
                "menu-panels",
                &[ToggleSideBar, ShowGit, ToggleMinimap, ToggleCodeOutline, ToggleOutlineFollow, ToggleConsole],
            ),
            Submenu(
                "menu-text-markers",
                &[ToggleWhitespace, SelectWhitespace, ToggleLineEndings, ToggleControlCharacters, ToggleIndentGuides],
            ),
            Separator,
            Submenu("menu-font-size", &[FontLarger, FontSmaller, FontReset]),
            Command(ToggleTheme),
            Command(SelectLanguage),
        ],
    ),
    (
        "menu-text",
        &[
            Command(Cmd::LineTool(LineTool::Sort)),
            Command(Cmd::LineTool(LineTool::Unique)),
            Command(Cmd::LineTool(LineTool::RemoveBlank)),
            Command(Cmd::LineTool(LineTool::Trim)),
            Command(RemoveBidiControls),
            Separator,
            Command(Uppercase),
            Command(Lowercase),
        ],
    ),
    (
        "menu-plugins",
        &[Command(OpenPluginsFolder), Command(ReloadPlugins), Separator, PluginCommands],
    ),
    (
        "menu-window",
        &[
            Command(PrevFile),
            Command(NextFile),
            Command(MoveToNewWindow),
            Separator,
            Command(SplitRight),
            Command(SplitDown),
            Command(FocusOtherPane),
            Command(CloseSplit),
            Separator,
            Command(CloseWindow),
        ],
    ),
    ("menu-help", &[Command(About)]),
];

#[cfg(any(target_os = "macos", test))]
pub(crate) fn commands(entries: &[Entry]) -> impl Iterator<Item = &Cmd> {
    entries.iter().flat_map(|entry| match entry {
        Command(cmd) => std::slice::from_ref(cmd),
        Submenu(_, commands) => commands,
        Separator | PluginCommands => &[],
    })
}

/// A stable label for a menu toggle. The command palette keeps its action labels.
pub(crate) fn check_label(cmd: &Cmd) -> Option<&'static str> {
    Some(match cmd {
        ToggleReadOnly => "menu-read-only",
        ToggleSideBar => "menu-sidebar",
        ToggleMinimap => "menu-right-navigation",
        ToggleConsole => "console-title",
        ToggleCodeOutline => "menu-outline",
        ToggleOutlineFollow => "menu-outline-follow",
        ToggleRulers => "menu-column-rulers",
        ToggleWordWrap => "menu-word-wrap",
        ToggleTablePreview => "menu-table-preview",
        ToggleWhitespace => "menu-whitespace",
        ToggleLineEndings => "menu-line-endings",
        ToggleControlCharacters => "menu-control-characters",
        ToggleIndentGuides => "menu-indent-guides",
        ToggleTheme => "menu-dark-theme",
        _ => return None,
    })
}

pub(crate) fn label(cmd: &Cmd) -> &'static str {
    check_label(cmd).unwrap_or_else(|| cmd.describe().0)
}

pub(crate) fn plugin_label<'a>(app: &App, id: &'a str) -> Cow<'a, str> {
    app.console.plugins.menu_label(id, app.locale)
}

pub(crate) fn is_checked(app: &App, cmd: &Cmd) -> bool {
    match cmd {
        ToggleReadOnly => app.tabs.get(app.cur).is_some_and(|tab| tab.locked),
        ToggleSideBar => app.side_open,
        ToggleMinimap => !app.settings.hide_minimap,
        ToggleConsole => app.console.open && app.available_command(cmd),
        ToggleCodeOutline => app.settings.code_outline,
        ToggleOutlineFollow => app.settings.outline_follow_editor,
        ToggleRulers => app.settings.show_rulers,
        ToggleWordWrap => app.settings.wrap_enabled(),
        ToggleTablePreview => app.table_preview_active(),
        ToggleWhitespace => app.settings.draw_white_space != crate::prefs::WhitespaceMode::None,
        ToggleLineEndings => app.settings.show_line_endings,
        ToggleControlCharacters => app.settings.show_control_characters,
        ToggleIndentGuides => app.settings.indent_guides_enabled(),
        ToggleTheme => app.pal.appearance == crate::theme::Scheme::Dark,
        _ => false,
    }
}
