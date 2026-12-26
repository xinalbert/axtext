//! Scans PyMOL and ChimeraX command boundaries and returns located issues.

type Position = (usize, usize);
type Issue = (usize, &'static str, ((usize, usize), String));
pub(super) type Scan = (usize, Vec<Issue>);

struct Report {
    count: usize,
    limit: usize,
    issues: Vec<Issue>,
}

impl Report {
    fn error(&mut self, (line, column): Position, width: usize, code: &'static str, detail: &str) {
        self.count += 1;
        if self.issues.len() < self.limit {
            self.issues
                .push((line, code, ((column, column + width), detail.to_owned())));
        }
    }
}

struct Block {
    sentinel: String,
    line: usize,
}

#[derive(Default)]
struct Statement {
    text: String,
    // Byte offsets within the logical command. The host caps the source at 8 MiB.
    groups: Vec<u32>,
}

pub(super) fn check(source: &str, pml: bool, limit: usize) -> Scan {
    let mut report = Report {
        count: 0,
        limit,
        issues: Vec::new(),
    };
    let mut statement = Statement::default();
    let mut block: Option<Block> = None;
    let mut continued = None;
    let mut offset = 0;
    let mut last_line = 0;
    for (index, line) in source.split_inclusive('\n').enumerate() {
        let line_number = index + 1;
        last_line = line_number;
        let row_offset = offset;
        offset += line.len();
        let row = line.trim_end();
        if let Some(open) = &block {
            if row.trim_start() == open.sentinel {
                block = None;
            }
            continue;
        }
        if continued.is_none() && (row.is_empty() || row.trim_start().starts_with('#')) {
            continue;
        }
        if pml && row.ends_with('\\') {
            continued.get_or_insert((row_offset, line_number));
            continue;
        }
        let (start, first_line) = continued.take().unwrap_or((row_offset, line_number));
        block = statement.scan(
            &source[start..row_offset + row.len()],
            first_line,
            pml,
            &mut report,
        );
    }
    if let Some(block) = block {
        report.error((block.line, 0), 0, "unterminated_block", &block.sentinel);
    }
    if continued.is_some() {
        report.error((last_line, 0), 0, "unfinished_continuation", "");
    }
    (report.count, report.issues)
}

impl Statement {
    fn scan(
        &mut self,
        source: &str,
        first_line: usize,
        pml: bool,
        report: &mut Report,
    ) -> Option<Block> {
        self.text.clear();
        self.groups.clear();
        let mut start = None;
        let mut quote = None;
        let mut offset = 0;
        let mut rows = source.split('\n').peekable();
        let mut line = first_line;
        while let Some(raw_row) = rows.next() {
            let row = raw_row.trim_end();
            let row = if rows.peek().is_some() {
                row.strip_suffix('\\').unwrap()
            } else {
                row
            };
            let mut segment = 0;
            let mut previous = '\0';
            let mut escaped = false;
            for (index, (byte, ch)) in row.char_indices().enumerate() {
                let before = std::mem::replace(&mut previous, ch);
                let position = (line, index + 1);
                if start.is_none() {
                    if ch.is_whitespace() {
                        segment = byte + ch.len_utf8();
                        continue;
                    }
                    if ch == '#' || (pml && ch == '/') {
                        segment = row.len();
                        break;
                    }
                    start = Some(position);
                }
                if let Some((active, _)) = quote {
                    if escaped {
                        escaped = false;
                    } else if ch == '\\' {
                        escaped = true;
                    } else if ch == active {
                        quote = None;
                    }
                    continue;
                }
                match ch {
                    '\'' | '"' if byte == segment || " \t,=([{".contains(before) => {
                        quote = Some((ch, position));
                    }
                    '(' | '[' | '{' if pml => self.groups.push((offset + byte) as u32),
                    ')' | ']' | '}' if pml => {
                        let opening = match ch {
                            ')' => b'(',
                            ']' => b'[',
                            _ => b'{',
                        };
                        if self
                            .groups
                            .last()
                            .is_some_and(|&i| source.as_bytes()[i as usize] == opening)
                        {
                            self.groups.pop();
                        } else {
                            report.error(position, 1, "closing_delimiter", "");
                        }
                    }
                    ';' if self.groups.is_empty() => {
                        self.append(&row[segment..byte]);
                        if let Some(block) = self.inspect(start.take().unwrap(), pml, report) {
                            return Some(block);
                        }
                        self.text.clear();
                        segment = byte + 1;
                    }
                    _ => {}
                }
            }
            self.append(&row[segment..]);
            offset += raw_row.len() + 1;
            line += 1;
        }
        if let Some((_, position)) = quote {
            report.error(position, 1, "open_quote", "");
        } else if let Some(&opening) = self.groups.last() {
            let mut prefix = source[..opening as usize].split('\n');
            let column = prefix.next_back().unwrap().chars().count() + 1;
            report.error(
                (first_line + prefix.count(), column),
                1,
                "opening_delimiter",
                "",
            );
        } else if let Some(position) = start {
            return self.inspect(position, pml, report);
        }
        None
    }

    fn append(&mut self, part: &str) {
        if !part.is_empty() {
            if !self.text.is_empty() {
                self.text.push(' ');
            }
            self.text.push_str(part);
        }
    }

    fn inspect(&self, position: Position, pml: bool, report: &mut Report) -> Option<Block> {
        let text = self.text.trim_start();
        let (name, args) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
        let args = args.trim();
        if pml && matches!(name, "python" | "skip" | "embed") {
            let mut sentinel = None;
            for (index, arg) in args.split(',').enumerate() {
                if let Some((key, value)) = arg.split_once('=') {
                    if key.trim() == "sentinel" {
                        let value = value.trim();
                        if !value.is_empty() {
                            sentinel = Some(value);
                        }
                        break;
                    }
                } else if index == if name == "embed" { 2 } else { 0 } && !arg.trim().is_empty() {
                    sentinel = Some(arg.trim());
                }
            }
            return Some(Block {
                sentinel: sentinel.map_or_else(|| format!("{name} end"), str::to_owned),
                line: position.0,
            });
        }
        if args.is_empty() || (pml && args.starts_with(',')) {
            let usage = match (pml, name) {
                (true, "load") => "load filename",
                (true, "run") => "run filename",
                (true, "@") => "@filename",
                (false, "open") => "open filename",
                (false, "runscript") => "runscript filename",
                (_, "save") => "save filename",
                _ => return None,
            };
            report.error(position, name.len(), "missing_filename", usage);
        }
        None
    }
}
