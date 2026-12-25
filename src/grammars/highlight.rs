use std::collections::HashMap;
use std::time::{Duration, Instant};

use irosashi::{ScopeListId, Session, StateStack, Token, TokenizeOptions};

use crate::buffer::{Buffer, WeakRow};
use crate::syntax::Scope;

pub struct Span {
    pub start: usize,
    pub end: usize,
    pub scope: Scope,
}

struct LineState {
    text: Option<WeakRow>,
    end: StateStack,
}

pub struct Highlight {
    session: Session,
    states: Vec<LineState>,
    colors: HashMap<ScopeListId, Scope>,
}

impl Highlight {
    pub fn new(session: Session) -> Self {
        Self {
            session,
            states: Vec::new(),
            colors: HashMap::new(),
        }
    }

    // Persistent buffer lines keep their allocation across edits and undo.
    pub fn retain_unchanged(&mut self, buffer: &Buffer) -> usize {
        let unchanged = self
            .states
            .iter()
            .zip(buffer.lines())
            .take_while(|(cached, text)| {
                cached.text.as_ref().is_some_and(|old| old.matches(text))
            })
            .count();
        self.states.truncate(unchanged);
        unchanged
    }

    pub fn spans(
        &mut self,
        buffer: &Buffer,
        line: usize,
        start: Instant,
        max_line_bytes: usize,
    ) -> Option<Vec<Span>> {
        let options = TokenizeOptions {
            max_line_length: Some(max_line_bytes),
        };
        let mut scanned = 0;
        while self.states.len() < line {
            if scanned > 0 && start.elapsed() >= Duration::from_millis(4) {
                return None;
            }
            self.scan(buffer, self.states.len(), options);
            scanned += 1;
        }
        let tokens = self.scan(buffer, line, options);
        Some(
            tokens
                .into_iter()
                .filter_map(|token| {
                    let scope = *self.colors.entry(token.scopes).or_insert_with(|| {
                        self.session
                            .scope_names(token.scopes)
                            .into_iter()
                            .rev()
                            .find_map(scope_color)
                            .unwrap_or(Scope::Text)
                    });
                    (scope != Scope::Text).then_some(Span {
                        start: token.start,
                        end: token.end,
                        scope,
                    })
                })
                .collect(),
        )
    }

    fn scan(&mut self, buffer: &Buffer, line: usize, options: TokenizeOptions) -> Vec<Token> {
        let initial;
        let before = if line == 0 {
            initial = self.session.initial_state();
            &initial
        } else {
            &self.states[line - 1].end
        };
        let text = &buffer.lines()[line];
        // One byte past the limit is enough to trigger the tokenizer's
        // overlong-line handling, even for an offscreen chunked row.
        let probe;
        let source = if let Some(limit) = options.max_line_length.filter(|&n| text.len() > n) {
            probe = text.slice(0, limit + 1).1;
            probe.as_ref()
        } else {
            &**text
        };
        let result = self.session.tokenize_line(source, before, line == 0, options);
        if line == self.states.len() {
            self.states.push(LineState {
                text: text.downgrade(),
                end: result.state,
            });
        }
        if result.diagnostic.is_some() {
            Vec::new()
        } else {
            result.tokens
        }
    }
}

fn scope_color(name: &str) -> Option<Scope> {
    let mut components = name.split('.');
    match (components.next()?, components.next()) {
        ("comment", _) => Some(Scope::Comment),
        ("string", _) => Some(Scope::String),
        ("constant", Some("numeric")) => Some(Scope::Number),
        ("constant", _) => Some(Scope::Constant),
        ("keyword", Some("operator")) => Some(Scope::Operator),
        ("keyword", _) => Some(Scope::Keyword),
        ("storage", _) => Some(Scope::Storage),
        ("support", _) => Some(Scope::Support),
        ("variable", _) => Some(Scope::Variable),
        ("entity", Some("name")) if name.starts_with("entity.name.tag.") => Some(Scope::Tag),
        ("entity", Some("other")) if name.starts_with("entity.other.attribute-name.") => {
            Some(Scope::Variable)
        }
        ("entity", _) | ("markup", Some("heading")) => Some(Scope::Entity),
        ("punctuation", _) => Some(Scope::Punct),
        ("invalid", _) => Some(Scope::Invalid),
        ("markup", Some("inserted")) => Some(Scope::Added),
        ("markup", Some("deleted")) => Some(Scope::Removed),
        ("markup", Some("changed")) => Some(Scope::Changed),
        _ => None,
    }
}
