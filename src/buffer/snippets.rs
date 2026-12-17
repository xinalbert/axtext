use super::{Buffer, EditOffset, Pt, Region};
use crate::prefs::snippets::{is_prefix_char, Part, Snippets, MAX_PREFIX_CHARS};
use crate::syntax::Lang;
use std::ops::Range;

#[derive(Clone, Debug)]
struct Stop {
    number: u32,
    range: Range<Pt>,
}

#[derive(Clone, Debug)]
pub(super) struct Session {
    /// Text order disambiguates adjacent empty stops at the same point.
    stops: Vec<Stop>,
    active: usize,
    revision: u64,
    lang: Lang,
}

impl Session {
    fn contains(&self, regions: &[Region]) -> bool {
        let [region] = regions else { return false };
        let active = &self.stops[self.active].range;
        active.start <= region.range().start && region.range().end <= active.end
    }

    pub(super) fn track(&mut self, replaced: &Range<Pt>, end: Pt, revision: u64) -> bool {
        let active = &mut self.stops[self.active].range;
        if replaced.start < active.start || active.end < replaced.end {
            return false;
        }
        let offset = EditOffset {
            before: replaced.end,
            after: end,
        };
        active.end = offset.map(active.end);
        for stop in &mut self.stops[self.active + 1..] {
            stop.range = offset.map(stop.range.start)..offset.map(stop.range.end);
        }
        self.revision = revision;
        true
    }
}

impl Buffer {
    pub(crate) fn expand_snippet(&mut self, snippets: &Snippets, now_ms: f64) -> bool {
        let [region] = self.regions.as_slice() else {
            return false;
        };
        if !region.is_empty() || self.fast_layout || !snippets.has_language(self.lang) {
            return false;
        }

        let head = region.head;
        let window_start = head.col.saturating_sub(MAX_PREFIX_CHARS + 1);
        let (_, window) = self.lines[head.line].slice(window_start, head.col - window_start);
        let prefix_len = window
            .chars()
            .rev()
            .take_while(|ch| is_prefix_char(*ch))
            .count();
        if prefix_len == 0 || prefix_len > MAX_PREFIX_CHARS {
            return false;
        }
        let start = Pt::new(head.line, head.col - prefix_len);
        if self.char_at(head).is_some_and(is_prefix_char) {
            return false;
        }
        let (_, prefix) = self.lines[head.line].slice(start.col, prefix_len);
        let Some(template) = snippets.get(self.lang, &prefix) else {
            return false;
        };
        if crate::code::cursor_context(self, start) != crate::code::CursorContext::Code {
            return false;
        }

        let line = self.line_text(start.line);
        let indent_len = line
            .bytes()
            .take_while(|ch| matches!(ch, b' ' | b'\t'))
            .count();
        let base = &line[..indent_len];
        let unit = self.indent_unit();
        let mut text = String::new();
        let mut point = start;
        let mut stops = Vec::new();
        let mut at_indent = false;
        for part in &template.parts {
            let (literal, number) = match part {
                Part::Text(literal) => (literal, None),
                Part::Stop { number, text } => (text, Some(*number)),
            };
            let stop_start = point;
            for ch in literal.chars() {
                match ch {
                    '\n' => {
                        text.push('\n');
                        text.push_str(base);
                        point = Pt::new(point.line + 1, indent_len);
                        at_indent = true;
                    }
                    '\t' if at_indent => {
                        text.push_str(&unit);
                        point.col += unit.len();
                    }
                    _ => {
                        text.push(ch);
                        point.col += 1;
                        at_indent &= ch == ' ';
                    }
                }
            }
            if let Some(number) = number {
                stops.push(Stop {
                    number,
                    range: stop_start..point,
                });
            }
        }

        self.snippet = None;
        self.replace_ranges([(start..head, text)], now_ms);
        let active = stops
            .iter()
            .enumerate()
            .min_by_key(|(_, stop)| stop.order())
            .unwrap()
            .0;
        self.snippet = Some(Session {
            stops,
            active,
            revision: self.revision,
            lang: self.lang,
        });
        self.select_snippet_stop();
        true
    }

    pub(crate) fn has_active_snippet(&self) -> bool {
        self.snippet.as_ref().is_some_and(|session| {
            session.lang == self.lang
                && session.revision == self.revision
                && session.contains(&self.regions)
        })
    }

    pub(super) fn check_snippet_selection(&mut self) {
        if !self.has_active_snippet() {
            self.cancel_snippet();
        }
    }

    pub(crate) fn cancel_snippet(&mut self) {
        self.snippet = None;
    }

    pub(crate) fn jump_snippet(&mut self, backwards: bool) -> bool {
        self.check_snippet_selection();
        let Some(session) = &mut self.snippet else {
            return false;
        };
        let current = session.stops[session.active].order();
        let stops = session.stops.iter().enumerate();
        let next = if backwards {
            stops
                .filter(|(_, stop)| stop.order() < current)
                .max_by_key(|(_, stop)| stop.order())
        } else {
            stops
                .filter(|(_, stop)| stop.order() > current)
                .min_by_key(|(_, stop)| stop.order())
        };
        if let Some((index, _)) = next {
            session.active = index;
            self.select_snippet_stop();
        }
        true
    }

    fn select_snippet_stop(&mut self) {
        let session = self.snippet.as_ref().unwrap();
        let stop = &session.stops[session.active];
        let final_stop = stop.number == 0;
        let range = stop.range.clone();
        self.set_regions(vec![Region::sel(range.start, range.end)]);
        self.reveal = Some(range.end);
        if final_stop {
            self.snippet = None;
        }
    }
}

impl Stop {
    fn order(&self) -> (bool, u32) {
        (self.number == 0, self.number)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::Settings;

    #[test]
    fn snippets_use_the_current_language_and_leave_other_tabs_to_indent() {
        let snippets = serde_json::from_str::<Snippets>(
            r#"{
            "python": {"def":"${2:late} ${1:早} $0"},
            "rust": {"def":"other template"}
        }"#,
        )
        .unwrap();
        let buffer = |text: &str, lang, col| {
            let mut buffer = Buffer::from_text(text, &Settings::default());
            buffer.lang = lang;
            buffer.set_single_caret(Pt::new(0, col));
            buffer
        };
        let mut python = buffer("def", Lang::Python, 3);
        assert!(python.expand_snippet(&snippets, 0.0));
        assert_eq!(python.selection_text(), "早");
        python.insert("first", 1.0);
        assert!(python.jump_snippet(false));
        assert_eq!(python.selection_text(), "late");
        python.set_single_caret(Pt::new(0, 9));
        assert!(!python.jump_snippet(false));

        let mut rust = buffer("def", Lang::Rust, 3);
        assert!(rust.expand_snippet(&snippets, 0.0));
        assert_eq!(rust.line_text(0), "other template");
        assert!(!rust.has_active_snippet());

        for (text, lang, col) in [
            ("def", Lang::Markdown, 3),
            ("before_def", Lang::Python, 10),
            ("define", Lang::Python, 3),
            ("# def", Lang::Python, 5),
            ("\"def\"", Lang::Python, 4),
        ] {
            assert!(!buffer(text, lang, col).expand_snippet(&snippets, 0.0));
        }
    }
}
