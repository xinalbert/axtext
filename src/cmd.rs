//! Commands, overlay model and input intents.

use crate::buffer::{Pt, Region};
use crate::grammars::Selection;
use crate::view::widgets::{CommandPaletteState, PaletteItem};

/// A command the editor can run; the goto overlay lists these.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Cmd {
    New,
    Open,
    CompareFiles,
    OpenSettings,
    About,
    OpenFolder(Option<std::path::PathBuf>),
    FileAction(crate::ui::file_actions::FileAction),
    Save,
    SaveAs,
    SaveAll,
    FileFormat,
    Reload,
    CancelOpen,
    PreviousPage,
    NextPage,
    ToggleReadOnly,
    Close,
    CloseAll,
    Undo,
    Redo,
    Cut,
    Copy,
    RequestPaste,
    RemoveBidiControls,
    Paste(String),
    SelectAll,
    SplitSelectionIntoLines,
    AddNextOccurrence,
    SkipOccurrence,
    ToggleComment,
    DuplicateLine,
    DeleteLine,
    JoinLines,
    LineTool(crate::buffer::LineTool),
    EditLineRange {
        start: usize,
        end: usize,
        edit: crate::buffer::LineRangeEdit,
    },
    ReplaceSpans {
        spans: Vec<(Pt, Pt)>,
        text: String,
    },
    Indent,
    Outdent,
    SwapLineUp,
    SwapLineDown,
    Uppercase,
    Lowercase,
    Find,
    FindInFiles,
    FindInLargeFile,
    Replace,
    IncrementalFind,
    FindNext,
    FindPrev,
    FindAll,
    TogglePreserveCase,
    ToggleWholeWord,
    ToggleRegex,
    HidePanel,
    NextResult,
    GotoOverlay,
    CommandPalette,
    PluginPalette,
    GotoLine,
    ToggleSideBar,
    ShowGit,
    NextFile,
    PrevFile,
    SelectTab(usize),
    MoveFileLeft,
    MoveFileRight,
    MoveToNewWindow,
    CloseWindow,
    SplitRight,
    SplitDown,
    FocusOtherPane,
    CloseSplit,
    FontLarger,
    FontSmaller,
    FontReset,
    ToggleMinimap,
    ToggleConsole,
    RunPlugin(String),
    ReloadPlugins,
    OpenPluginsFolder,
    ToggleCodeOutline,
    ToggleOutlineFollow,
    ToggleOutlineBrackets,
    ToggleRulers,
    ToggleWordWrap,
    ToggleTablePreview,
    ToggleCentered,
    ToggleWhitespace,
    SelectWhitespace,
    SetWhitespace(crate::prefs::WhitespaceMode),
    ToggleLineEndings,
    ToggleControlCharacters,
    ToggleIndentGuides,
    ToggleFold,
    FoldAt(usize),
    ToggleTheme,
    SelectSyntax,
    SetSyntax(Selection),
    SelectLanguage,
    SetLanguage(crate::i18n::Language),
    TogglePanel,
    CopyPath,
    DeleteToWordEnd,
    DeleteWordBack,
    PageUp,
    PageDown,
    PageUpSelect,
    PageDownSelect,
    Home,
    End,
    HomeSelect,
    EndSelect,
    WordLeft,
    WordRight,
    WordLeftSelect,
    WordRightSelect,
    AddLineBelow,
    AddLineAbove,
    SelectLine,
    ReplaceCurrent,
    ReplaceAll,
    ToggleCaseSensitive,
    ShowOutput,
    RunExternalCommand,
    LaunchExternalCommand(String),
    StopExternalCommand,
    /// Open a file by path, from the goto overlay or the side bar.
    OpenPath(String),
    Quit,
}

impl Cmd {
    pub(crate) fn available_in_settings_form(&self) -> bool {
        matches!(
            self,
            Self::About | Self::OpenSettings | Self::New | Self::Open | Self::CompareFiles | Self::OpenPath(_)
                | Self::OpenFolder(_) | Self::Save | Self::SaveAll | Self::Close | Self::CloseAll
                | Self::CloseWindow | Self::Quit | Self::NextFile | Self::PrevFile
                | Self::SelectTab(_) | Self::MoveFileLeft | Self::MoveFileRight | Self::MoveToNewWindow
                | Self::ReloadPlugins | Self::OpenPluginsFolder
        )
    }

    pub(crate) fn available_in_settings(&self) -> bool {
        self.available_in_settings_form() || self.edits_document() || matches!(
            self,
            Self::Copy | Self::RequestPaste
                | Self::SelectAll | Self::FocusOtherPane | Self::Find | Self::Replace | Self::IncrementalFind
                | Self::FindNext | Self::FindPrev | Self::FindAll | Self::ReplaceCurrent | Self::ReplaceAll
                | Self::ToggleCaseSensitive | Self::ToggleWholeWord | Self::ToggleRegex | Self::TogglePreserveCase
                | Self::HidePanel | Self::GotoLine
                | Self::Home | Self::End | Self::HomeSelect | Self::EndSelect | Self::WordLeft
                | Self::WordRight | Self::WordLeftSelect | Self::WordRightSelect | Self::PageUp
                | Self::PageDown | Self::PageUpSelect | Self::PageDownSelect
                | Self::SelectLine | Self::ToggleFold | Self::FoldAt(_)
        )
    }

    /// (Fluent message ID, keybinding hint)
    pub fn describe(&self) -> (&'static str, &'static str) {
        use Cmd::*;
        match self {
            New => ("cmd-new", "⌘N"),
            Open => ("cmd-open", "⌘O"),
            CompareFiles => ("cmd-compare-files", ""),
            OpenSettings => ("cmd-open-settings", "⌘,"),
            About => ("native-about", ""),
            FileAction(action) => (action.message_id(), ""),
            Save => ("cmd-save", "⌘S"),
            SaveAs => ("cmd-save-as", "⇧⌘S"),
            SaveAll => ("cmd-save-all", "⌥⌘S"),
            FileFormat => ("cmd-file-format", ""),
            Reload => ("cmd-reload", ""),
            CancelOpen => ("cmd-cancel-open", ""),
            PreviousPage => ("cmd-previous-page", ""),
            NextPage => ("cmd-next-page", ""),
            ToggleReadOnly => ("cmd-toggle-read-only", ""),
            Close => ("cmd-close", "⌘W"),
            CloseAll => ("cmd-close-all", "⌥⌘W"),
            Undo => ("cmd-undo", "⌘Z"),
            Redo => ("cmd-redo", "⇧⌘Z"),
            Cut => ("cmd-cut", "⌘X"),
            Copy => ("cmd-copy", "⌘C"),
            RequestPaste | Paste(_) => ("cmd-request-paste", "⌘V"),
            RemoveBidiControls => ("cmd-remove-bidi-controls", ""),
            SelectAll => ("cmd-select-all", "⌘A"),
            SplitSelectionIntoLines => ("cmd-split-selection-into-lines", ""),
            AddNextOccurrence => ("cmd-add-next-occurrence", ""),
            SkipOccurrence => ("cmd-skip-occurrence", "⌘K ⌘D"),
            ToggleComment => ("cmd-toggle-comment", "⌘/"),
            DuplicateLine => ("cmd-duplicate-line", ""),
            DeleteLine => ("cmd-delete-line", ""),
            JoinLines => ("cmd-join-lines", ""),
            LineTool(tool) => (tool.message_id(), ""),
            EditLineRange { edit, .. } => (
                match edit {
                    crate::buffer::LineRangeEdit::Sort => crate::buffer::LineTool::Sort.message_id(),
                    crate::buffer::LineRangeEdit::Delete => "cmd-delete-line",
                    crate::buffer::LineRangeEdit::Join => "cmd-join-lines",
                },
                "",
            ),
            ReplaceSpans { .. } => ("cmd-replace-all", ""),
            Indent => ("cmd-indent", "⌘]"),
            Outdent => ("cmd-outdent", "⌘["),
            SwapLineUp => ("cmd-swap-line-up", "⌃⌘↑"),
            SwapLineDown => ("cmd-swap-line-down", "⌃⌘↓"),
            Uppercase => ("cmd-uppercase", ""),
            Lowercase => ("cmd-lowercase", "⌃⌘U"),
            Find => ("cmd-find", "⌘F"),
            FindInFiles => ("cmd-find-in-files", "⌥⇧⌘F"),
            FindInLargeFile => ("cmd-find-in-large-file", ""),
            Replace => ("cmd-replace", "⌥⌘F"),
            IncrementalFind => ("cmd-incremental-find", "⌘I"),
            FindNext => ("cmd-find-next", "⌘G"),
            FindPrev => ("cmd-find-prev", "⇧⌘G"),
            FindAll => ("cmd-find-all", "⇧⌘F"),
            TogglePreserveCase => ("cmd-toggle-preserve-case", ""),
            ToggleWholeWord => ("cmd-toggle-whole-word", "F5"),
            ToggleRegex => ("cmd-toggle-regex", ""),
            HidePanel => ("cmd-hide-panel", "Esc"),
            NextResult => ("cmd-next-result", "F4"),
            GotoOverlay => ("cmd-goto-overlay", "⌘T"),
            CommandPalette => ("cmd-command-palette", "⇧⌘P"),
            PluginPalette => ("plugins-search", "⌘P"),
            GotoLine => ("cmd-goto-line", "⌃G"),
            ToggleSideBar => ("cmd-toggle-side-bar", "⌘K ⌘B"),
            ShowGit => ("cmd-show-git", "⌃⇧G"),
            NextFile => ("cmd-next-file", "⌃⇥"),
            PrevFile => ("cmd-prev-file", "⌃⇧⇥"),
            SelectTab(_) => ("cmd-select-tab", ""),
            MoveFileLeft => ("cmd-move-file-left", "⌘⇧←"),
            MoveFileRight => ("cmd-move-file-right", "⌘⇧→"),
            MoveToNewWindow => ("cmd-move-to-new-window", ""),
            CloseWindow => ("cmd-close-window", ""),
            SplitRight => ("cmd-split-right", ""),
            SplitDown => ("cmd-split-down", ""),
            FocusOtherPane => ("cmd-focus-other-pane", ""),
            CloseSplit => ("cmd-close-split", ""),
            FontLarger => ("cmd-font-larger", "⌘+"),
            FontSmaller => ("cmd-font-smaller", "⌘-"),
            FontReset => ("cmd-font-reset", "⌘0"),
            ToggleMinimap => ("cmd-toggle-minimap", "⌘K ⌘M"),
            ToggleConsole => ("cmd-toggle-console", ""),
            RunPlugin(_) => ("plugins-run", ""),
            ReloadPlugins => ("plugins-reload", ""),
            OpenPluginsFolder => ("plugins-open-folder", ""),
            ToggleCodeOutline => ("cmd-toggle-code-outline", ""),
            ToggleOutlineFollow => ("cmd-toggle-outline-follow", ""),
            ToggleOutlineBrackets => ("outline-brackets", ""),
            ToggleRulers => ("cmd-toggle-rulers", ""),
            ToggleTablePreview => ("cmd-toggle-table-preview", ""),
            ToggleWordWrap => ("cmd-toggle-word-wrap", ""),
            ToggleCentered => ("cmd-toggle-centered", "⇧⌘⌃U"),
            ToggleWhitespace => ("cmd-toggle-whitespace", ""),
            SelectWhitespace => ("cmd-select-whitespace", ""),
            SetWhitespace(mode) => (mode.message(), ""),
            ToggleLineEndings => ("cmd-toggle-line-endings", ""),
            ToggleControlCharacters => ("cmd-toggle-control-characters", ""),
            ToggleIndentGuides => ("cmd-toggle-indent-guides", ""),
            ToggleFold | FoldAt(_) => ("cmd-toggle-fold", ""),
            ToggleTheme => ("cmd-toggle-theme", ""),
            SelectSyntax | SetSyntax(_) => ("cmd-select-syntax", ""),
            SelectLanguage | SetLanguage(_) => ("cmd-select-language", ""),
            TogglePanel => ("cmd-toggle-panel", ""),
            CopyPath => ("cmd-copy-path", ""),
            DeleteToWordEnd => ("cmd-delete-to-word-end", "⌘⌦"),
            DeleteWordBack => ("cmd-delete-word-back", "⌥⌫"),
            PageUp => ("cmd-page-up", "⇞"),
            PageDown => ("cmd-page-down", "⇟"),
            PageUpSelect => ("cmd-page-up-select", "⇧⇞"),
            PageDownSelect => ("cmd-page-down-select", "⇧⇟"),
            Home => ("cmd-home", "⌘←"),
            End => ("cmd-end", "⌘→"),
            HomeSelect => ("cmd-home-select", "⇧⌘←"),
            EndSelect => ("cmd-end-select", "⇧⌘→"),
            WordLeft => ("cmd-word-left", "⌥←"),
            WordRight => ("cmd-word-right", "⌥→"),
            WordLeftSelect => ("cmd-word-left-select", "⌥⇧←"),
            WordRightSelect => ("cmd-word-right-select", "⌥⇧→"),
            AddLineBelow => ("cmd-add-line-below", "⌘⏎"),
            AddLineAbove => ("cmd-add-line-above", "⇧⌘⏎"),
            Quit => ("cmd-quit", "⌘Q"),
            OpenFolder(_) => ("cmd-open-folder", "⌘K ⌘O"),
            OpenPath(_) => ("cmd-open-path", ""),
            SelectLine => ("cmd-select-line", ""),
            ReplaceCurrent => ("cmd-replace-current", ""),
            ReplaceAll => ("cmd-replace-all", "⌘⌥R"),
            ToggleCaseSensitive => ("cmd-toggle-case-sensitive", ""),
            ShowOutput => ("cmd-show-output", ""),
            RunExternalCommand | LaunchExternalCommand(_) => ("cmd-run-external", ""),
            StopExternalCommand => ("cmd-stop-external", ""),
        }
    }

    pub fn group(&self) -> &'static str {
        use Cmd::*;
        match self {
            About => "menu-help",
            New | Open | CompareFiles | OpenSettings | Save | SaveAs | SaveAll | Close | CloseAll | CopyPath | OpenFolder(_)
            | FileFormat | Reload | ToggleReadOnly => "menu-file",
            Undo | Redo | Cut | Copy | RequestPaste | RemoveBidiControls | Paste(_) | SelectAll | FileAction(_) => "menu-edit",
            LineTool(_) | EditLineRange { .. } | ReplaceSpans { .. } => "menu-text",
            PluginPalette | RunPlugin(_) | ReloadPlugins | OpenPluginsFolder => "menu-plugins",
            SplitSelectionIntoLines
            | AddNextOccurrence
            | SkipOccurrence
            | ToggleComment
            | DuplicateLine
            | DeleteLine
            | JoinLines
            | Indent
            | Outdent
            | SwapLineUp
            | SwapLineDown
            | Uppercase
            | Lowercase
            | AddLineBelow
            | AddLineAbove
            | DeleteToWordEnd
            | DeleteWordBack => "group-line",
            Find | FindInFiles | FindInLargeFile | Replace | IncrementalFind | FindNext | FindPrev | FindAll | NextResult
            | TogglePreserveCase | ToggleWholeWord | ToggleRegex | HidePanel => "group-find",
            GotoOverlay | CommandPalette | GotoLine | ToggleSideBar | TogglePanel => {
                "group-goto"
            }
            NextFile | PrevFile | SelectTab(_) | MoveFileLeft | MoveFileRight | MoveToNewWindow | CloseWindow
            | SplitRight | SplitDown | FocusOtherPane | CloseSplit => "group-tabs",
            _ => "menu-view",
        }
    }
}

impl Cmd {
    /// Commands which operate on the active document require an open tab.
    pub(crate) fn requires_document(&self) -> bool {
        use Cmd::*;
        !matches!(self,
            New | Open | CompareFiles | About | OpenSettings | OpenFolder(_) | OpenPath(_) | FileAction(_)
                | CancelOpen | CloseWindow | Quit | GotoOverlay | CommandPalette
                | ToggleSideBar | ShowGit | FindInFiles | HidePanel | TogglePanel | ShowOutput
                | RunExternalCommand | LaunchExternalCommand(_) | StopExternalCommand
                | ReloadPlugins | OpenPluginsFolder
                | FontLarger | FontSmaller | FontReset | ToggleMinimap | ToggleCodeOutline
                | ToggleOutlineFollow | ToggleOutlineBrackets | ToggleRulers
                | ToggleWordWrap | ToggleCentered | ToggleWhitespace | SelectWhitespace | SetWhitespace(_)
                | ToggleLineEndings | ToggleControlCharacters | ToggleIndentGuides
                | ToggleTheme | SelectLanguage | SetLanguage(_)
        )
    }

    pub(crate) fn available_in_comparison(&self, has_document: bool) -> bool {
        !self.requires_document()
            || matches!(self, Self::Close | Self::CloseAll)
            || (has_document && matches!(self, Self::NextFile | Self::PrevFile | Self::SelectTab(_)))
    }

    pub(crate) fn available_in_table_preview(&self) -> bool {
        use Cmd::*;
        !self.requires_document()
            || matches!(self, ToggleTablePreview | Save | SaveAs | SaveAll | Reload | CopyPath
                | Close | CloseAll | NextFile | PrevFile | SelectTab(_) | MoveFileLeft | MoveFileRight
                | MoveToNewWindow | SplitRight | SplitDown | FocusOtherPane | CloseSplit)
    }

    pub fn edits_document(&self) -> bool {
        use Cmd::*;
        matches!(
            self,
            Undo | Redo
                | Cut
                | Paste(_)
                | RemoveBidiControls
                | ToggleComment
                | DuplicateLine
                | DeleteLine
                | JoinLines
                | LineTool(_)
                | EditLineRange { .. }
                | ReplaceSpans { .. }
                | Indent
                | Outdent
                | SwapLineUp
                | SwapLineDown
                | Uppercase
                | Lowercase
                | DeleteToWordEnd
                | DeleteWordBack
                | AddLineBelow
                | AddLineAbove
                | ReplaceCurrent
                | ReplaceAll
        )
    }
}

/// A pending user action collected while reading input.
#[derive(Clone, Debug)]
pub enum Intent {
    Cmd(Cmd),
    Insert(String),
    InsertTab,
    PreviousSnippetStop,
    CancelSnippet,
    CommitIme(String),
    DeleteIme {
        before: usize,
        after: usize,
    },
    Backspace,
    Delete,
    DeleteToLineStart,
    KillToLineEnd,
    Yank,
    OpenLine,
    Transpose,
    Enter,
    /// (position, keep_selection)
    MoveCaret(Pt, bool),
    DragTo(Pt),
    BeginDrag(Pt),
    AddCaret(Pt),
    SelectRegions(Vec<Region>),
    Wheel(f32),
    WheelH(f32),
    MinimapClick(f32),
}

/// What the bottom panel shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PanelKind {
    Find,
    Replace,
    Output,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayMode {
    Files,
    Commands,
    Plugins,
    ExternalCommands,
    Syntax,
    Language,
    Whitespace,
}

pub struct Overlay {
    pub mode: OverlayMode,
    pub state: CommandPaletteState,
    pub candidates: OverlayCandidates,
    pub(crate) file_scan: Option<crate::ui::FileScan>,
}

pub struct Item {
    pub label: String,
    pub title: Option<String>,
    pub detail: String,
    pub cmd: Cmd,
}

impl Overlay {
    pub fn new(mode: OverlayMode, items: Vec<Item>) -> Self {
        Self {
            mode,
            state: CommandPaletteState::default(),
            candidates: OverlayCandidates::new(items, mode == OverlayMode::Files),
            file_scan: None,
        }
    }
}

pub struct OverlayCandidates {
    items: Vec<Item>,
    search_text: Vec<(String, String)>,
    query: String,
    order: Vec<usize>,
    unfiltered_limit: usize,
}

impl OverlayCandidates {
    const SEARCH_LIMIT: usize = 400;

    pub(crate) fn new(items: Vec<Item>, files: bool) -> Self {
        let folded = |text: &str| -> String { text.chars().flat_map(char::to_lowercase).collect() };
        let search_text = items.iter().map(|item| {
            let label = match &item.title {
                Some(title) => folded(&format!("{}  ·  {title}", item.label)),
                None => folded(&item.label),
            };
            (label, folded(&item.detail))
        }).collect();
        let unfiltered_limit = if files { Self::SEARCH_LIMIT } else { usize::MAX };
        Self {
            search_text,
            order: (0..items.len().min(unfiltered_limit)).collect(),
            items,
            query: String::new(),
            unfiltered_limit,
        }
    }

    pub fn get(&self, id: usize) -> Option<&Item> {
        self.items.get(id)
    }

    pub fn results(&mut self, query: &str) -> Vec<PaletteItem<'_, usize>> {
        let query = query.trim();
        if query != self.query {
            self.query.clear();
            self.query.push_str(query);
            self.order.clear();
            if query.is_empty() {
                self.order.extend(0..self.items.len().min(self.unfiltered_limit));
            } else {
                let query: Vec<_> = query.chars().flat_map(char::to_lowercase).collect();
                let mut scored = Vec::new();
                for (id, (label, detail)) in self.search_text.iter().enumerate() {
                    let label = fuzzy_score(&query, label).map(|score| score + 40);
                    let detail = fuzzy_score(&query, detail).map(|score| score / 2);
                    if let Some(score) = label.into_iter().chain(detail).max() {
                        scored.push((id, score));
                    }
                }
                let compare = |&(a_id, a_score): &(usize, i64), &(b_id, b_score): &(usize, i64)| {
                    b_score
                        .cmp(&a_score)
                        .then_with(|| self.items[a_id].label.cmp(&self.items[b_id].label))
                        .then_with(|| a_id.cmp(&b_id))
                };
                if scored.len() > Self::SEARCH_LIMIT {
                    scored.select_nth_unstable_by(Self::SEARCH_LIMIT, compare);
                    scored.truncate(Self::SEARCH_LIMIT);
                }
                scored.sort_unstable_by(compare);
                self.order.extend(scored.into_iter().map(|(id, _)| id));
            }
        }
        self.order
            .iter()
            .map(|&id| {
                let item = &self.items[id];
                PaletteItem {
                    id,
                    label: &item.label,
                    title: item.title.as_deref(),
                    detail: &item.detail,
                }
            })
            .collect()
    }
}

/// Scoring used by the goto overlay: a fuzzy subsequence match with bonuses
/// for word boundaries and runs, penalties for gaps (the studied editor's
/// `show_overlay` behaviour, reproduced, not copied).
fn fuzzy_score(query: &[char], text: &str) -> Option<i64> {
    let mut qi = 0usize;
    let mut score: i64 = 0;
    let mut last: Option<usize> = None;
    let mut boundary = true;
    for (ti, tc) in text.chars().enumerate() {
        if tc == query[qi] {
            score += if boundary { 14 } else { 4 };
            if let Some(l) = last {
                if ti == l + 1 {
                    score += 8;
                } else {
                    score -= (ti - l - 1) as i64;
                }
            }
            if ti < 3 {
                score += 6 - ti as i64;
            }
            last = Some(ti);
            qi += 1;
            if qi == query.len() {
                return Some(score);
            }
        }
        boundary = matches!(tc, '/' | '_' | '-' | ' ' | '.' | '\\');
    }
    None
}
