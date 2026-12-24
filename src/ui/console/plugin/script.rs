//! Compiles a plugin once and exposes editor operations on a disposable buffer.

use super::super::{find_editor_command, OUTPUT_LIMIT, PLUGIN_COMMANDS};
use crate::{buffer::Buffer, cmd::Cmd, i18n::Locale};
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
    values::{none::NoneType, Heap, OwnedFrozenValue, Value},
};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    sync::OnceLock,
    time::{Duration, Instant},
};

pub(in super::super) const TEXT_LIMIT: usize = 8 * 1024 * 1024;
const HEAP_LIMIT: usize = 64 * 1024 * 1024;
const TICK_LIMIT: u64 = 200_000;
const TIME_LIMIT: Duration = Duration::from_secs(1);
const PRINT_LIMIT: usize = 64 * 1024;

pub(in super::super) struct Arguments {
    pub usage: String,
    pub examples: Vec<String>,
    pub required: bool,
}

pub(in super::super) struct Command {
    pub description: Option<String>,
    pub arguments: Option<Arguments>,
    // Straight-line recipes can show their steps in help and expose read-only availability.
    pub steps: Option<Vec<&'static Cmd>>,
    function: OwnedFrozenValue,
}

impl Command {
    pub fn run(
        &self,
        buf: &Buffer,
        read_only: bool,
        locale: Locale,
        now: f64,
        args: &str,
    ) -> Result<(Buffer, Vec<String>)> {
        check_size(buf.plugin_text_bytes())?;
        let draft = Draft {
            buffer: RefCell::new(buf.plugin_draft()),
            output: RefCell::new(Output::default()),
            read_only,
            locale,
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
        Ok((draft.buffer.into_inner(), draft.output.into_inner().lines))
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
        let (description, arguments) = match docstring {
            Some(docstring) => command_help(name, docstring)?,
            None => (None, None),
        };
        let steps = body.iter().map(literal_step).collect::<Result<Vec<_>>>()?;
        let steps = steps.into_iter().collect::<Option<Vec<_>>>();
        ensure!(
            functions
                .insert(name.clone(), (description, arguments, steps))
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
        .map(|(name, (description, arguments, steps))| {
            let function = frozen.get(&name)?;
            ensure!(
                function.value().get_type() == "function",
                "Plugin command {name} must be a function"
            );
            Ok((
                name,
                Command {
                    description,
                    arguments,
                    steps,
                    function,
                },
            ))
        })
        .collect()
}

fn command_help(name: &str, docstring: &str) -> Result<(Option<String>, Option<Arguments>)> {
    let docstring = docstring.trim();
    let mut body = docstring;
    let mut examples = Vec::new();
    while let Some((rest, line)) = body.rsplit_once('\n') {
        let Some(example) = line.trim().strip_prefix("Example:") else {
            break;
        };
        examples.push(example.trim());
        body = rest;
    }
    let (description, usage_line) = body.rsplit_once('\n').unwrap_or(("", body));
    let Some(usage) = usage_line.trim().strip_prefix("Usage:").filter(|_| !examples.is_empty()) else {
        return Ok((Some(docstring.to_owned()), None));
    };
    let usage = usage.trim();
    ensure!(
        usage.starts_with(['<', '[']) && examples.iter().all(|example| !example.is_empty()),
        "Plugin command {name} needs Usage starting with < or [ and nonempty Example lines"
    );
    let description = description.trim();
    Ok((
        (!description.is_empty()).then(|| description.to_owned()),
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
    read_only: bool,
    locale: Locale,
    now: f64,
    args: Vec<String>,
}

#[derive(Default)]
struct Output {
    lines: Vec<String>,
    bytes: usize,
}

impl Output {
    fn append(&mut self, message: &str) -> Result<()> {
        let bytes = self.bytes + message.len() + 1;
        let lines = message.split('\n');
        ensure!(
            bytes <= PRINT_LIMIT && self.lines.len() + lines.clone().count() <= OUTPUT_LIMIT,
            "Plugin output exceeds 64 KiB or 400 lines"
        );
        self.lines.extend(lines.map(str::to_owned));
        self.bytes = bytes;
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

    fn print(message: &str, eval: &mut Evaluator) -> anyhow::Result<NoneType> {
        active_draft(eval)?.output.borrow_mut().append(message)?;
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
