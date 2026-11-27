//! Commands, overlay model and input intents.

use crate::buffer::Pt;
use crate::syntax;

/// A command the editor can run; the goto overlay lists these.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Cmd {
    New,
    Open,
    OpenFolder(String),
    Save,
    SaveAs,
    SaveAll,
    Close,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste(String),
    SelectAll,
    SplitSelectionIntoLines,
    AddNextOccurrence,
    SkipOccurrence,
    ToggleComment,
    DuplicateLine,
    DeleteLine,
    JoinLines,
    Indent,
    Outdent,
    SwapLineUp,
    SwapLineDown,
    Uppercase,
    Lowercase,
    Find,
    Replace,
    IncrementalFind,
    FindNext,
    FindPrev,
    FindAll,
    TogglePreserveCase,
    ToggleWholeWord,
    HidePanel,
    NextResult,
    GotoOverlay,
    CommandPalette,
    GotoSymbol,
    GotoLine,
    ToggleSideBar,
    NextFile,
    PrevFile,
    MoveFileLeft,
    MoveFileRight,
    FontLarger,
    FontSmaller,
    FontReset,
    ToggleMinimap,
    ToggleWordWrap,
    ToggleCentered,
    ToggleWhitespace,
    ToggleIndentGuides,
    ToggleTheme,
    SetSyntax(syntax::Lang),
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
    SelectToStart,
    SelectToEnd,
    AddLineBelow,
    AddLineAbove,
    SelectLine,
    ReplaceCurrent,
    ReplaceAll,
    ToggleCaseSensitive,
    ShowConsole,
    /// Index into the symbol list, from the goto-symbol overlay.
    GotoLineNum(usize),
    /// Open a file by path, from the goto overlay or the side bar.
    OpenPath(String),
    Quit,
    None,
}

impl Cmd {
    /// (label, keybinding hint)
    pub fn describe(&self) -> (&'static str, &'static str) {
        use Cmd::*;
        match self {
            New => ("New File", "⇧⌘N"),
            Open => ("Open…", "⌘O"),
            Save => ("Save", "⌘S"),
            SaveAs => ("Save As…", "⇧⌘S"),
            SaveAll => ("Save All", "⌥⌘S"),
            Close => ("Close File", "⌘W"),
            Undo => ("Undo", "⌘Z"),
            Redo => ("Redo", "⇧⌘Z"),
            Cut => ("Cut", "⌘X"),
            Copy => ("Copy", "⌘C"),
            Paste(_) => ("Paste", "⌘V"),
            SelectAll => ("Select All", "⌘A"),
            SplitSelectionIntoLines => ("Split Selection into Lines", "⇧⌘L"),
            AddNextOccurrence => ("Add Next Occurrence", "⌘D"),
            SkipOccurrence => ("Skip Occurrence", "⌘K ⌘D"),
            ToggleComment => ("Toggle Comment", "⌘/"),
            DuplicateLine => ("Duplicate Line", "⇧⌘D"),
            DeleteLine => ("Delete Line", "⇧⌘K"),
            JoinLines => ("Join Lines", "⇧⌘J"),
            Indent => ("Indent", "⌘]"),
            Outdent => ("Outdent", "⌘["),
            SwapLineUp => ("Swap Line Up", "⌃⌘↑"),
            SwapLineDown => ("Swap Line Down", "⌃⌘↓"),
            Uppercase => ("Upper Case", "⇧⌘U"),
            Lowercase => ("Lower Case", "⌃⌘U"),
            Find => ("Find", "⌘F"),
            Replace => ("Replace", "⌥⌘F"),
            IncrementalFind => ("Incremental Find", "⌘I"),
            FindNext => ("Find Next", "⌘G"),
            FindPrev => ("Find Previous", "⇧⌘G"),
            FindAll => ("Select All Occurrences", "⌘⇧I"),
            TogglePreserveCase => ("Find: Preserve Case", "F6"),
            ToggleWholeWord => ("Find: Whole Word", "F5"),
            HidePanel => ("Hide Panel", "Esc"),
            NextResult => ("Next Result", "F4"),
            GotoOverlay => ("Goto Anything", "⌘P"),
            CommandPalette => ("Command Palette", "⇧⌘P"),
            GotoSymbol => ("Goto Symbol", "⌘R"),
            GotoLine => ("Goto Line", "⌃G"),
            ToggleSideBar => ("Toggle Sidebar", "⌘K ⌘B"),
            NextFile => ("Next Tab", "⌃⇥"),
            PrevFile => ("Previous Tab", "⌃⇧⇥"),
            MoveFileLeft => ("Move File Left", "⌘⇧←"),
            MoveFileRight => ("Move File Right", "⌘⇧→"),
            FontLarger => ("Font Larger", "⌘+"),
            FontSmaller => ("Font Smaller", "⌘-"),
            FontReset => ("Reset Font Size", "⌘0"),
            ToggleMinimap => ("Toggle Minimap", "⌘K ⌘M"),
            ToggleWordWrap => ("Toggle Word Wrap", ""),
            ToggleCentered => ("Toggle Distraction Free", "⇧⌘⌃U"),
            ToggleWhitespace => ("Toggle White Space", ""),
            ToggleIndentGuides => ("Toggle Indent Guides", ""),
            ToggleTheme => ("Toggle Light / Dark", ""),
            SetSyntax(_) => ("Set Syntax", ""),
            TogglePanel => ("Show / Hide Panel", "⌃`"),
            CopyPath => ("Copy File Path", ""),
            DeleteToWordEnd => ("Delete to Word End", "⌘⌦"),
            DeleteWordBack => ("Delete Word Back", "⌥⌫"),
            PageUp => ("Page Up", "⇞"),
            PageDown => ("Page Down", "⇟"),
            PageUpSelect => ("Select Page Up", "⇧⇞"),
            PageDownSelect => ("Select Page Down", "⇧⇟"),
            Home => ("Home", "⌘←"),
            End => ("End", "⌘→"),
            HomeSelect => ("Select to Home", "⇧⌘←"),
            EndSelect => ("Select to End", "⇧⌘→"),
            WordLeft => ("Word Left", "⌥←"),
            WordRight => ("Word Right", "⌥→"),
            WordLeftSelect => ("Select Word Left", "⌥⇧←"),
            WordRightSelect => ("Select Word Right", "⌥⇧→"),
            SelectToStart => ("Select to Start", "⌘⇧↑"),
            SelectToEnd => ("Select to End of File", "⌘⇧↓"),
            AddLineBelow => ("Add Line After", "⌘⏎"),
            AddLineAbove => ("Add Line Before", "⇧⌘⏎"),
            Quit => ("Quit", "⌘Q"),
            OpenFolder(_) => ("Open Folder…", "⌘K ⌘O"),
            OpenPath(_) => ("Open File", ""),
            SelectLine => ("Select Line", "⌘L"),
            ReplaceCurrent => ("Replace", "⌘⇧R"),
            ReplaceAll => ("Replace All", "⌘⌥R"),
            ToggleCaseSensitive => ("Find: Case Sensitive", "F4"),
            ShowConsole => ("Show Console", "⌃`"),
            GotoLineNum(_) => ("Goto Symbol", ""),
            None => ("", ""),
        }
    }

    pub fn keywords(&self) -> &'static str {
        use Cmd::*;
        match self {
            New => "new file blank tab",
            Open => "open file browse load",
            Save => "save write",
            SaveAs => "save as rename copy write",
            SaveAll => "save all write",
            Close => "close tab file quit",
            Undo => "undo revert back",
            Redo => "redo forward",
            Cut => "cut move clipboard",
            Copy => "copy clipboard",
            Paste(_) => "paste clipboard insert",
            SelectAll => "select all",
            SplitSelectionIntoLines => "multiple cursors carets lines split",
            AddNextOccurrence => "multiple cursors select next occurrence word",
            SkipOccurrence => "multiple cursors skip occurrence",
            ToggleComment => "comment uncomment block toggle hash slash",
            DuplicateLine => "duplicate copy line",
            DeleteLine => "delete remove line cut",
            JoinLines => "join merge lines",
            Indent => "indent right tab",
            Outdent => "outdent left unindent",
            SwapLineUp => "move swap line up",
            SwapLineDown => "move swap line down",
            Uppercase => "upper case capitalise",
            Lowercase => "lower case",
            Find => "find search",
            Replace => "replace substitute",
            IncrementalFind => "incremental find quick",
            FindNext => "find next",
            FindPrev => "find previous",
            FindAll => "find all select occurrences",
            GotoOverlay => "goto file open recent fuzzy",
            CommandPalette => "command palette actions all",
            GotoSymbol => "goto symbol function definition outline",
            GotoLine => "goto line number jump",
            ToggleSideBar => "sidebar folder tree show hide",
            TogglePanel => "panel console result show hide",
            FontLarger => "font zoom in bigger text size",
            FontSmaller => "font zoom out smaller text size",
            FontReset => "font reset size default",
            ToggleMinimap => "minimap overview show hide",
            ToggleWordWrap => "word wrap line",
            ToggleCentered => "distraction free zen centered focus",
            ToggleWhitespace => "white space tabs visible dot",
            ToggleIndentGuides => "indent guides line vertical",
            ToggleTheme => "theme light dark colour scheme",
            _ => "",
        }
    }

    pub fn group(&self) -> &'static str {
        use Cmd::*;
        match self {
            New | Open | Save | SaveAs | SaveAll | Close | CopyPath | OpenFolder(_) => "File",
            Undo | Redo | Cut | Copy | Paste(_) | SelectAll => "Edit",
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
            | DeleteWordBack => "Line",
            Find
            | Replace
            | IncrementalFind
            | FindNext
            | FindPrev
            | FindAll
            | NextResult
            | TogglePreserveCase
            | ToggleWholeWord
            | HidePanel => "Find",
            GotoOverlay | CommandPalette | GotoSymbol | GotoLine | ToggleSideBar | TogglePanel => {
                "Goto"
            }
            NextFile | PrevFile | MoveFileLeft | MoveFileRight => "Tabs",
            _ => "View",
        }
    }
}

/// A pending user action collected while reading input.
#[derive(Clone, Debug)]
pub enum Intent {
    Cmd(Cmd),
    Insert(String),
    Backspace,
    Delete,
    Enter,
    /// (position, keep_selection)
    MoveCaret(Pt, bool),
    SetMark(Pt),
    ClearMark,
    DragTo(Pt),
    BeginDrag(Pt),
    Wheel(f32),
    WheelH(f32),
    MinimapClick(f32),
    Nothing,
}

/// What the bottom panel shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PanelKind {
    Find,
    Replace,
    Console,
    Results(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayMode {
    Files,
    Commands,
    Symbols,
    Projects,
}

#[derive(Clone, Debug)]
pub struct Overlay {
    pub mode: OverlayMode,
    pub query: String,
    pub items: Vec<Item>,
    pub selected: usize,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub label: String,
    pub detail: String,
    pub score: i64,
    pub cmd: Cmd,
}

impl Overlay {
    pub fn new(mode: OverlayMode) -> Self {
        Overlay {
            mode,
            query: String::new(),
            items: Vec::new(),
            selected: 0,
        }
    }
}

/// Scoring used by the goto overlay: a fuzzy subsequence match with bonuses
/// for word boundaries and runs, penalties for gaps (the studied editor's
/// `show_overlay` behaviour, reproduced, not copied).
pub fn fuzzy_score(query: &str, text: &str) -> Option<i64> {
    if query.is_empty() {
        return Some(0);
    }
    let q: Vec<char> = query.chars().flat_map(|c| c.to_lowercase()).collect();
    let t: Vec<char> = text.chars().flat_map(|c| c.to_lowercase()).collect();
    let mut qi = 0usize;
    let mut score: i64 = 0;
    let mut last: Option<usize> = None;
    for (ti, &tc) in t.iter().enumerate() {
        if qi < q.len() && tc == q[qi] {
            let boundary = ti == 0 || matches!(t[ti - 1], '/' | '_' | '-' | ' ' | '.' | '\\');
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
        }
    }
    if qi == q.len() {
        Some(score)
    } else {
        None
    }
}
