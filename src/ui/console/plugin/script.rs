//! Compiles a plugin once and exposes editor operations on a disposable buffer.

use super::super::{
    find_editor_command, DiagnosticLevel, DiagnosticMark, OUTPUT_LIMIT, PLUGIN_COMMANDS,
};
use crate::{
    buffer::{Buffer, Pt},
    cmd::Cmd,
    i18n::Locale,
};
use anyhow::{anyhow, bail, ensure, Result};
use starlark::{
    any::ProvidesStaticType,
    environment::{Globals, GlobalsBuilder, Module},
    eval::Evaluator,
    starlark_module,
    syntax::{
        ast::{ArgumentP, AstLiteral, AstStmt, ExprP, StmtP},
        AstModule, Dialect,
    },
    values::{
        list::UnpackList,
        none::{NoneOr, NoneType},
        Heap, OwnedFrozenValue, Value,
    },
};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    ops::Range,
    sync::OnceLock,
    time::{Duration, Instant},
};

mod gro;
mod viewer;

pub(in super::super) const TEXT_LIMIT: usize = 8 * 1024 * 1024;
const HEAP_LIMIT: usize = 64 * 1024 * 1024;
const TICK_LIMIT: u64 = 200_000;
const TIME_LIMIT: Duration = Duration::from_secs(1);
const PRINT_LIMIT: usize = 64 * 1024;

type ScriptPoint = (i32, i32);
type FixedIntegerIssue = ((usize, usize, usize), usize, NoneOr<i64>);

pub(in super::super) struct RunResult {
    pub buffer: Buffer,
    pub changed: bool,
    pub output: Vec<PluginOutput>,
    pub highlights: Option<Vec<Range<Pt>>>,
    pub diagnostic_marks: Option<Vec<DiagnosticMark>>,
}

pub(in super::super) enum PluginOutput {
    Text(String),
    Diagnostic {
        level: DiagnosticLevel,
        message: String,
        location: Option<(u64, Pt)>,
    },
}

#[derive(Clone)]
pub(in super::super) struct Arguments {
    pub usage: String,
    pub examples: Vec<String>,
    pub required: bool,
}

#[derive(Clone)]
pub(in super::super) struct Command {
    help: CommandHelp,
    pub arguments: Option<Arguments>,
    // Straight-line recipes can show their steps in help and expose read-only availability.
    pub steps: Option<Vec<&'static Cmd>>,
    function: OwnedFrozenValue,
}

#[derive(Clone, Default)]
struct HelpText {
    title: Option<String>,
    description: Option<String>,
}

impl HelpText {
    fn parse(text: &str) -> Self {
        let text = text.trim();
        let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
        let (title, description) = match first.strip_prefix("Title:") {
            Some(title) => (
                Some(title.trim()).filter(|title| !title.is_empty()),
                rest.trim(),
            ),
            None => (None, text),
        };
        Self {
            title: title.map(str::to_owned),
            description: (!description.is_empty()).then(|| description.to_owned()),
        }
    }
}

#[derive(Clone, Default)]
struct CommandHelp {
    default: HelpText,
    localized: BTreeMap<String, HelpText>,
}

impl Command {
    pub(super) fn title(&self, locale: Locale) -> Option<&str> {
        self.help
            .localized
            .get(locale.tag())
            .and_then(|help| help.title.as_deref())
            .or(self.help.default.title.as_deref())
    }

    pub(super) fn description(&self, locale: Locale) -> Option<&str> {
        self.help
            .localized
            .get(locale.tag())
            .and_then(|help| help.description.as_deref())
            .or(self.help.default.description.as_deref())
    }

    pub fn run(
        &self,
        buf: Buffer,
        read_only: bool,
        locale: Locale,
        syntax: Option<&str>,
        now: f64,
        args: &str,
    ) -> Result<RunResult> {
        check_size(buf.plugin_text_bytes())?;
        let original_revision = buf.revision();
        let original_lines = buf.lines().clone();
        let draft = Draft {
            buffer: RefCell::new(buf),
            output: RefCell::new(Output::default()),
            highlights: RefCell::new(None),
            diagnostic_marks: RefCell::new(None),
            read_only,
            locale,
            syntax: syntax.map(str::to_owned),
            now,
            args: args.split_whitespace().map(str::to_owned).collect(),
        };
        Module::with_temp_heap(|module| {
            let function = module.heap().access_owned_frozen_value(&self.function);
            let mut eval = Evaluator::new(&module);
            eval.extra = Some(&draft);
            let start = set_limits(&mut eval)?;
            eval.eval_function(function, &[], &[])
                .map_err(starlark_error)?;
            check_limits(&eval, start)
        })?;
        let buffer = draft.buffer.into_inner();
        let highlights = draft.highlights.into_inner().map(|(revision, ranges)| {
            if revision == buffer.revision() {
                ranges
            } else {
                Vec::new()
            }
        });
        let diagnostic_marks = draft.diagnostic_marks.into_inner().map(|marks| {
            marks
                .into_iter()
                .filter_map(|(revision, mark)| (revision == buffer.revision()).then_some(mark))
                .collect()
        });
        Ok(RunResult {
            changed: buffer.revision() != original_revision && buffer.lines() != &original_lines,
            buffer,
            output: draft.output.into_inner().lines,
            highlights,
            diagnostic_marks,
        })
    }
}

pub(super) fn compile(filename: &str, source: &str) -> Result<BTreeMap<String, Command>> {
    let dialect = Dialect {
        enable_load: false,
        ..Dialect::Standard
    };
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let ast = AstModule::parse(filename, source.to_owned(), &dialect).map_err(starlark_error)?;
    let mut functions = BTreeMap::new();
    for statement in statements(ast.statement()) {
        let StmtP::Def(def) = &statement.node else {
            continue;
        };
        let name = &def.name.node.ident;
        if name.starts_with('_') {
            continue;
        }
        ensure!(name.len() <= 48, "Plugin command name is too long: {name}");
        ensure!(
            def.params.is_empty(),
            "Declare plugin command {name} as def {name}() and read console arguments with args(). Start helper names with _."
        );
        let body = statements(&def.body);
        let (docstring, body) = match body.split_first() {
            Some((first, rest)) => match &first.node {
                StmtP::Expression(expr) => match &expr.node {
                    ExprP::Literal(AstLiteral::String(value)) => {
                        (Some(value.node.as_str()), rest)
                    }
                    _ => (None, body),
                },
                _ => (None, body),
            },
            None => (None, body),
        };
        let (help, arguments) = match docstring {
            Some(docstring) => command_help(name, docstring)?,
            None => (CommandHelp::default(), None),
        };
        let steps = body.iter().map(literal_step).collect::<Result<Vec<_>>>()?;
        let steps = steps.into_iter().collect::<Option<Vec<_>>>();
        ensure!(
            functions
                .insert(name.clone(), (help, arguments, steps))
                .is_none(),
            "Duplicate plugin command {name}"
        );
    }
    ensure!(!functions.is_empty(), "Define a command with def name():");

    static GLOBALS: OnceLock<Globals> = OnceLock::new();
    let globals = GLOBALS.get_or_init(|| GlobalsBuilder::standard().with(editor_api).build());
    let frozen = Module::with_temp_heap(|module| {
        let mut eval = Evaluator::new(&module);
        let start = set_limits(&mut eval)?;
        eval.eval_module(ast, globals).map_err(starlark_error)?;
        check_limits(&eval, start)?;
        drop(eval);
        Ok::<_, anyhow::Error>(module.freeze()?)
    })?;

    functions
        .into_iter()
        .map(|(name, (help, arguments, steps))| {
            let function = frozen.get(&name)?;
            ensure!(
                function.value().get_type() == "function",
                "Plugin command {name} must be a function"
            );
            Ok((
                name,
                Command {
                    help,
                    arguments,
                    steps,
                    function,
                },
            ))
        })
        .collect()
}

fn command_help(name: &str, docstring: &str) -> Result<(CommandHelp, Option<Arguments>)> {
    let (docstring, arguments) = command_arguments(name, docstring.trim())?;
    let docstring = docstring.trim();
    let line_starts = std::iter::once(0).chain(docstring.match_indices('\n').map(|(end, _)| end + 1));
    let mut sections = line_starts
        .filter_map(|start| {
            let header = docstring[start..].lines().next()?.trim();
            Some((start, header.strip_prefix("@locale ")?))
        })
        .peekable();
    let default_end = sections.peek().map_or(docstring.len(), |&(start, _)| start);
    let mut localized = BTreeMap::new();
    while let Some((start, tag)) = sections.next() {
        let end = sections.peek().map_or(docstring.len(), |&(start, _)| start);
        let block = &docstring[start..end];
        let text = block.split_once('\n').map_or("", |(_, text)| text);
        ensure!(
            localized
                .insert(tag.trim().to_owned(), HelpText::parse(text))
                .is_none(),
            "Plugin command {name} has more than one @locale {tag} section"
        );
    }
    let help = CommandHelp {
        default: HelpText::parse(&docstring[..default_end]),
        localized,
    };
    Ok((help, arguments))
}

fn command_arguments<'a>(name: &str, mut body: &'a str) -> Result<(&'a str, Option<Arguments>)> {
    let original = body;
    let mut examples = Vec::new();
    while let Some((rest, line)) = body.rsplit_once('\n') {
        let Some(example) = line.trim().strip_prefix("Example:") else {
            break;
        };
        examples.push(example.trim());
        body = rest;
    }
    let (description, usage_line) = body.rsplit_once('\n').unwrap_or(("", body));
    let Some(usage) = usage_line
        .trim()
        .strip_prefix("Usage:")
        .filter(|_| !examples.is_empty())
    else {
        return Ok((original, None));
    };
    let usage = usage.trim();
    ensure!(
        usage.starts_with(['<', '[']) && examples.iter().all(|example| !example.is_empty()),
        "Plugin command {name} needs Usage starting with < or [ and nonempty Example lines"
    );
    Ok((
        description,
        Some(Arguments {
            usage: usage.to_owned(),
            examples: examples.into_iter().rev().map(str::to_owned).collect(),
            required: usage.starts_with('<'),
        }),
    ))
}

fn statements(statement: &AstStmt) -> &[AstStmt] {
    match &statement.node {
        StmtP::Statements(body) => body,
        _ => std::slice::from_ref(statement),
    }
}

fn literal_step(statement: &AstStmt) -> Result<Option<&'static Cmd>> {
    let StmtP::Expression(expr) = &statement.node else {
        return Ok(None);
    };
    let ExprP::Call(callee, args) = &expr.node else {
        return Ok(None);
    };
    let (ExprP::Identifier(name), [arg]) = (&callee.node, args.args.as_slice()) else {
        return Ok(None);
    };
    let ArgumentP::Positional(arg) = &arg.node else {
        return Ok(None);
    };
    match &arg.node {
        ExprP::Literal(AstLiteral::String(step)) if name.node.ident == "run" => {
            editor_command(&step.node).map(Some)
        }
        _ => Ok(None),
    }
}

fn starlark_error(error: starlark::Error) -> anyhow::Error {
    anyhow!("{error}")
}

fn set_limits(eval: &mut Evaluator) -> Result<Instant> {
    eval.set_max_tick_count(TICK_LIMIT)?;
    eval.set_max_heap_size(HEAP_LIMIT)?;
    let start = Instant::now();
    eval.set_check_cancelled(Box::new(move || start.elapsed() >= TIME_LIMIT));
    Ok(start)
}

fn check_limits(eval: &Evaluator, start: Instant) -> Result<()> {
    ensure!(
        start.elapsed() < TIME_LIMIT,
        "Plugin exceeded its time limit"
    );
    ensure!(
        eval.get_total_tick_count() <= TICK_LIMIT,
        "Plugin exceeded its execution limit"
    );
    ensure!(
        eval.heap().peak_allocated_bytes() + eval.frozen_heap().allocated_bytes() <= HEAP_LIMIT,
        "Plugin exceeded its memory limit"
    );
    Ok(())
}

#[derive(ProvidesStaticType)]
struct Draft {
    buffer: RefCell<Buffer>,
    output: RefCell<Output>,
    highlights: RefCell<Option<(u64, Vec<Range<Pt>>)>>,
    diagnostic_marks: RefCell<Option<Vec<(u64, DiagnosticMark)>>>,
    read_only: bool,
    locale: Locale,
    syntax: Option<String>,
    now: f64,
    args: Vec<String>,
}

#[derive(Default)]
struct Output {
    lines: Vec<PluginOutput>,
    bytes: usize,
}

impl Output {
    fn reserve(&mut self, bytes: usize, lines: usize) -> Result<()> {
        let bytes = self.bytes + bytes + 1;
        ensure!(
            bytes <= PRINT_LIMIT && self.lines.len() + lines <= OUTPUT_LIMIT,
            "Plugin output exceeds 64 KiB or 400 lines"
        );
        self.bytes = bytes;
        Ok(())
    }

    fn append(&mut self, message: &str) -> Result<()> {
        let lines = message.split('\n');
        self.reserve(message.len(), lines.clone().count())?;
        self.lines
            .extend(lines.map(|line| PluginOutput::Text(line.to_owned())));
        Ok(())
    }
}

impl Draft {
    fn writable(&self) -> Result<()> {
        ensure!(
            !self.read_only,
            "{}",
            self.locale.text("status-document-read-only")
        );
        Ok(())
    }

    fn finish_edit(&self, buffer: &mut Buffer) -> Result<()> {
        buffer.clear_plugin_history();
        check_size(buffer.plugin_text_bytes())
    }
}

fn editor_command(name: &str) -> Result<&'static Cmd> {
    find_editor_command(name, PLUGIN_COMMANDS.iter())
        .ok_or_else(|| anyhow!("Unsupported editor command {name}"))
}

fn active_draft<'a>(eval: &'a Evaluator) -> Result<&'a Draft> {
    eval.extra
        .and_then(|value| value.downcast_ref::<Draft>())
        .ok_or_else(|| anyhow!("Call editor functions inside a plugin command"))
}

fn check_size(bytes: usize) -> Result<()> {
    ensure!(bytes <= TEXT_LIMIT, "Plugin text exceeds 8 MiB");
    Ok(())
}

fn document_point((line, column): ScriptPoint, buffer: &Buffer) -> Result<Pt> {
    ensure!(line > 0 && column > 0, "Document coordinates start at 1");
    let point = Pt::new(line as usize - 1, column as usize - 1);
    ensure!(
        buffer.clamp(point) == point,
        "Coordinate ({line}, {column}) is outside the document"
    );
    Ok(point)
}

fn script_point(point: Pt) -> (usize, usize) {
    (point.line + 1, point.col + 1)
}

fn document_range(start: ScriptPoint, end: ScriptPoint, buffer: &Buffer) -> Result<Range<Pt>> {
    let start = document_point(start, buffer)?;
    let end = document_point(end, buffer)?;
    ensure!(start <= end, "Range end must be at or after its start");
    Ok(start..end)
}

fn apply_replacements<'a>(
    draft: &Draft,
    edits: impl IntoIterator<Item = (ScriptPoint, ScriptPoint, &'a str)>,
) -> Result<NoneType> {
    draft.writable()?;
    let mut buffer = draft.buffer.borrow_mut();
    let mut bytes = 0;
    let mut edits = edits
        .into_iter()
        .map(|(start, end, value)| {
            bytes += value.len();
            check_size(bytes)?;
            Ok((document_range(start, end, &buffer)?, value))
        })
        .collect::<Result<Vec<_>>>()?;
    edits.sort_unstable_by_key(|(range, _)| std::cmp::Reverse(range.start));
    ensure!(
        edits.windows(2).all(|pair| {
            let (right, left) = (&pair[0].0, &pair[1].0);
            left.start < right.start && left.end <= right.start
        }),
        "Replacement ranges must not overlap or share a start"
    );
    if buffer.replace_ranges(edits, draft.now).is_some() {
        draft.finish_edit(&mut buffer)?;
    }
    Ok(NoneType)
}

#[starlark_module]
fn editor_api(builder: &mut GlobalsBuilder) {
    fn args(eval: &mut Evaluator) -> anyhow::Result<Vec<String>> {
        Ok(active_draft(eval)?.args.clone())
    }

    fn translate(value: &str, source: &str, target: &str) -> anyhow::Result<String> {
        check_size(value.len())?;
        ensure!(
            source.chars().count() == target.chars().count(),
            "Translation alphabets must have the same length"
        );
        let mapping: BTreeMap<_, _> = source.chars().zip(target.chars()).collect();
        ensure!(
            mapping.len() == source.chars().count(),
            "Translation source contains a repeated character"
        );
        let translated: String = value
            .chars()
            .map(|ch| mapping.get(&ch).copied().unwrap_or(ch))
            .collect();
        check_size(translated.len())?;
        Ok(translated)
    }

    fn text(eval: &mut Evaluator) -> anyhow::Result<String> {
        Ok(active_draft(eval)?.buffer.borrow().plugin_text())
    }

    fn cursor(eval: &mut Evaluator) -> anyhow::Result<(usize, usize)> {
        Ok(script_point(active_draft(eval)?.buffer.borrow().head()))
    }

    fn carets(eval: &mut Evaluator) -> anyhow::Result<Vec<(usize, usize)>> {
        let buffer = active_draft(eval)?.buffer.borrow();
        Ok(buffer
            .regions()
            .iter()
            .map(|region| script_point(region.head))
            .collect())
    }

    fn selections(eval: &mut Evaluator) -> anyhow::Result<Vec<((usize, usize), (usize, usize))>> {
        let buffer = active_draft(eval)?.buffer.borrow();
        Ok(buffer
            .regions()
            .iter()
            .filter(|region| !region.is_empty())
            .map(|region| {
                let range = region.range();
                (script_point(range.start), script_point(range.end))
            })
            .collect())
    }

    fn range_text(
        start: ScriptPoint,
        end: ScriptPoint,
        eval: &mut Evaluator,
    ) -> anyhow::Result<String> {
        let buffer = active_draft(eval)?.buffer.borrow();
        Ok(buffer.text_in(document_range(start, end, &buffer)?))
    }

    fn replace_range(
        start: ScriptPoint,
        end: ScriptPoint,
        value: &str,
        eval: &mut Evaluator,
    ) -> anyhow::Result<NoneType> {
        apply_replacements(active_draft(eval)?, [(start, end, value)])
    }

    fn replace_ranges(
        edits: UnpackList<(ScriptPoint, ScriptPoint, &str)>,
        eval: &mut Evaluator,
    ) -> anyhow::Result<NoneType> {
        apply_replacements(active_draft(eval)?, edits)
    }

    fn file_name(eval: &mut Evaluator) -> anyhow::Result<NoneOr<String>> {
        let buffer = active_draft(eval)?.buffer.borrow();
        Ok(NoneOr::from_option(
            buffer
                .path
                .as_deref()
                .and_then(std::path::Path::file_name)
                .map(|name| name.to_string_lossy().into_owned()),
        ))
    }

    fn syntax(eval: &mut Evaluator) -> anyhow::Result<NoneOr<String>> {
        Ok(NoneOr::from_option(active_draft(eval)?.syntax.clone()))
    }

    fn locale(eval: &mut Evaluator) -> anyhow::Result<&'static str> {
        Ok(active_draft(eval)?.locale.tag())
    }

    fn selection(
        #[starlark(require = named, default = false)] single: bool,
        eval: &mut Evaluator,
    ) -> anyhow::Result<String> {
        let buffer = active_draft(eval)?.buffer.borrow();
        ensure!(
            !single || buffer.regions().iter().filter(|region| !region.is_empty()).count() <= 1,
            "Select one contiguous range of text"
        );
        Ok(buffer.selection_text())
    }

    fn set_highlights(
        ranges: UnpackList<(ScriptPoint, ScriptPoint)>,
        eval: &mut Evaluator,
    ) -> anyhow::Result<NoneType> {
        let draft = active_draft(eval)?;
        let buffer = draft.buffer.borrow();
        let mut highlights = Vec::with_capacity(ranges.items.len());
        for (start, end) in ranges {
            let start = document_point(start, &buffer)?;
            let end = document_point(end, &buffer)?;
            ensure!(start < end, "Highlight end must come after its start");
            highlights.push(start..end);
        }
        draft
            .highlights
            .replace(Some((buffer.revision(), highlights)));
        Ok(NoneType)
    }

    fn clear_highlights(eval: &mut Evaluator) -> anyhow::Result<NoneType> {
        let draft = active_draft(eval)?;
        let revision = draft.buffer.borrow().revision();
        draft.highlights.replace(Some((revision, Vec::new())));
        Ok(NoneType)
    }

    fn parse_number<'v>(value: &str, heap: Heap<'v>) -> anyhow::Result<Value<'v>> {
        let value = value.trim();
        if let Ok(integer) = value.parse::<i64>() {
            return Ok(heap.alloc(integer));
        }
        Ok(value
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite())
            .map_or(Value::new_none(), |number| heap.alloc(number)))
    }

    fn _check_gro(source: &str, limit: usize) -> anyhow::Result<gro::Scan> {
        check_size(source.len())?;
        Ok(gro::check(source, limit.min(OUTPUT_LIMIT)))
    }

    fn _check_viewer(source: &str, pml: bool, limit: usize) -> anyhow::Result<viewer::Scan> {
        check_size(source.len())?;
        Ok(viewer::check(source, pml, limit.min(OUTPUT_LIMIT)))
    }

    // Keep fixed-width scans in native code while the script supplies the
    // repeating field constraints and turns failures into format diagnostics.
    fn _check_fixed_width_integers(
        rows: UnpackList<&str>,
        width: usize,
        rules: UnpackList<(i64, i64, i64)>,
        comment_prefix: &str,
        limit: usize,
    ) -> anyhow::Result<(usize, usize, Vec<FixedIntegerIssue>)> {
        ensure!(width > 0, "Field width must be positive");
        ensure!(
            !rules.items.is_empty() && rules.items.iter().all(|&(_, _, step)| step > 0),
            "Fixed-width fields require at least one rule with a positive divisor"
        );
        check_size(rows.items.iter().map(|row| row.len() + 1).sum())?;
        let mut issues = Vec::new();
        let mut invalid = 0;
        let mut count = 0;
        for (row_index, row) in rows.items.into_iter().enumerate() {
            let row = row.trim_end();
            if row.is_empty() || (!comment_prefix.is_empty() && row.starts_with(comment_prefix)) {
                continue;
            }
            let ends = row
                .char_indices()
                .step_by(width)
                .skip(1)
                .map(|(end, _)| end)
                .chain(std::iter::once(row.len()));
            let mut start = 0;
            for (column, end) in ends.enumerate() {
                let field = &row[start..end];
                let index = count % rules.items.len();
                let (min, max, divisor) = rules.items[index];
                let value = field.trim().parse::<i64>().ok();
                if !value.is_some_and(|value| {
                    value % divisor == 0 && (min..=max).contains(&(value / divisor))
                }) {
                    invalid += 1;
                    if issues.len() < limit.min(OUTPUT_LIMIT) {
                        let first = column * width + 1;
                        let value = value.map_or(NoneOr::None, NoneOr::Other);
                        issues.push((
                            (row_index, first, first + field.chars().count()),
                            index,
                            value,
                        ));
                    }
                }
                count += 1;
                start = end;
            }
        }
        Ok((count, invalid, issues))
    }

    fn print(message: &str, eval: &mut Evaluator) -> anyhow::Result<NoneType> {
        active_draft(eval)?.output.borrow_mut().append(message)?;
        Ok(NoneType)
    }

    fn diagnostic(
        level: &str,
        message: &str,
        #[starlark(default = NoneOr::None)] line: NoneOr<i32>,
        #[starlark(default = NoneOr::None)] column: NoneOr<i32>,
        #[starlark(require = named, default = NoneOr::None)] end_column: NoneOr<i32>,
        eval: &mut Evaluator,
    ) -> anyhow::Result<NoneType> {
        let draft = active_draft(eval)?;
        let line = line.into_option();
        let column = column.into_option();
        let end_column = end_column.into_option();
        let level = match level {
            "error" => DiagnosticLevel::Error,
            "warning" => DiagnosticLevel::Warning,
            "info" => DiagnosticLevel::Info,
            _ => bail!("Diagnostic level must be error, warning, or info"),
        };
        ensure!(
            !message.trim().is_empty() && !message.contains(['\r', '\n']),
            "Diagnostic message must contain one nonempty line"
        );
        ensure!(
            line.is_some() || (column.is_none() && end_column.is_none()),
            "A diagnostic column requires a line"
        );
        let buffer = draft.buffer.borrow();
        let location = line
            .map(|line| document_point((line, column.unwrap_or(1)), &buffer))
            .transpose()?;
        let revision = buffer.revision();
        let mark = match (line, location, end_column) {
            (Some(line), Some(start), Some(end_column)) => {
                let end = document_point((line, end_column), &buffer)?;
                ensure!(
                    start <= end,
                    "Diagnostic end column must be at or after its start"
                );
                Some(start..end)
            }
            (_, Some(start), None) if level != DiagnosticLevel::Info => {
                let line_len = buffer.line_len(start.line);
                let end_column = if column.is_some() {
                    (start.col + 1).min(line_len)
                } else {
                    line_len
                };
                Some(start..Pt::new(start.line, end_column))
            }
            _ => None,
        };
        let mut output = draft.output.borrow_mut();
        output.reserve(message.len(), 1)?;
        let mut marks = draft.diagnostic_marks.borrow_mut();
        let marks = marks.get_or_insert_with(Vec::new);
        if let Some(range) = mark {
            marks.push((revision, DiagnosticMark { level, range }));
        }
        output.lines.push(PluginOutput::Diagnostic {
            level,
            message: message.to_owned(),
            location: location.map(|point| (revision, point)),
        });
        Ok(NoneType)
    }

    fn clear_diagnostic_marks(eval: &mut Evaluator) -> anyhow::Result<NoneType> {
        active_draft(eval)?
            .diagnostic_marks
            .replace(Some(Vec::new()));
        Ok(NoneType)
    }

    fn replace_text(value: &str, eval: &mut Evaluator) -> anyhow::Result<NoneType> {
        let draft = active_draft(eval)?;
        draft.writable()?;
        check_size(value.len())?;
        let mut buffer = draft.buffer.borrow_mut();
        if buffer.plugin_text() != value {
            let range = buffer.document_range();
            buffer.replace_ranges([(range, value)], draft.now);
            draft.finish_edit(&mut buffer)?;
        }
        Ok(NoneType)
    }

    fn replace_selection(value: &str, eval: &mut Evaluator) -> anyhow::Result<NoneType> {
        let draft = active_draft(eval)?;
        draft.writable()?;
        let mut buffer = draft.buffer.borrow_mut();
        let ranges: Vec<_> = buffer
            .regions()
            .iter()
            .rev()
            .filter(|region| !region.is_empty())
            .map(|region| region.range())
            .collect();
        ensure!(
            !ranges.is_empty(),
            "Select text before calling replace_selection()"
        );
        check_size(value.len().saturating_mul(ranges.len()))?;
        buffer.replace_ranges(ranges.into_iter().map(|range| (range, value)), draft.now);
        draft.finish_edit(&mut buffer)?;
        Ok(NoneType)
    }

    fn run(name: &str, eval: &mut Evaluator) -> anyhow::Result<NoneType> {
        let cmd = editor_command(name)?;
        let draft = active_draft(eval)?;
        if cmd.edits_document() {
            draft.writable()?;
        }
        let mut buffer = draft.buffer.borrow_mut();
        match cmd {
            Cmd::SelectAll => buffer.select_all(),
            Cmd::LineTool(tool) => buffer.apply_line_tool(*tool, draft.now),
            Cmd::DeleteLine => buffer.delete_lines(draft.now),
            Cmd::JoinLines => buffer.join_lines(draft.now),
            Cmd::Uppercase => buffer.uppercase(draft.now),
            Cmd::Lowercase => buffer.lowercase(draft.now),
            Cmd::RemoveBidiControls => {
                buffer.remove_bidi_controls(draft.now);
            }
            _ => bail!("Unsupported editor command {name}"),
        }
        draft.finish_edit(&mut buffer)?;
        Ok(NoneType)
    }
}
