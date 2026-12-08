use super::App;
use crate::cmd::{Cmd, Intent};
use egui::{Context, Key, Modifiers, os::OperatingSystem};

impl App {
    pub(super) fn document_platform_key(
        &mut self,
        key: Key,
        modifiers: &Modifiers,
        ctx: &Context,
    ) -> bool {
        let os = ctx.os();
        let mac = os == OperatingSystem::Mac;
        let shift = modifiers.shift;
        let base = Modifiers {
            shift: false,
            ..*modifiers
        };
        let ctrl = if mac {
            Modifiers::CTRL
        } else {
            Modifiers::CTRL | Modifiers::COMMAND
        };
        let command = Modifiers::MAC_CMD | Modifiers::COMMAND;
        let idle = self.preedit.is_empty();
        use Key::*;

        if mac && base == ctrl && !shift {
            let intent = match key {
                A => Intent::Cmd(Cmd::Home),
                E => Intent::Cmd(Cmd::End),
                H => Intent::Backspace,
                D => Intent::Delete,
                K => Intent::KillToLineEnd,
                Y => Intent::Yank,
                O => Intent::OpenLine,
                T => Intent::Transpose,
                B | F | P | N | L => {
                    if idle {
                        match key {
                            B => self.move_caret_by(0, -1, false),
                            F => self.move_caret_by(0, 1, false),
                            P => self.move_caret_by(-1, 0, false),
                            N => self.move_caret_by(1, 0, false),
                            L => self.scroll_center_caret(),
                            _ => unreachable!(),
                        }
                        ctx.request_repaint();
                    }
                    return true;
                }
                _ => return false,
            };
            if idle {
                self.intents.push(intent);
            }
            return true;
        }

        match (mac, base, shift, key) {
            (true, m, _, ArrowUp | ArrowDown) if m == command => {
                self.select_document_edge(key == ArrowDown, shift);
            }
            (false, m, _, Home | End) if m == ctrl => {
                self.select_document_edge(key == End, shift);
            }
            (true, Modifiers::ALT, _, ArrowUp | ArrowDown) => {
                self.move_paragraph(key == ArrowDown, shift, os);
            }
            (false, m, _, ArrowUp | ArrowDown) if m == ctrl => {
                if idle {
                    self.move_paragraph(key == ArrowDown, shift, os);
                }
            }
            (true, m, false, Backspace) if m == command => {
                if idle {
                    self.intents.push(Intent::DeleteToLineStart);
                }
            }
            (true, Modifiers::NONE, false, Home | End | PageUp | PageDown) => {
                self.scroll_page_or_edge(matches!(key, End | PageDown), matches!(key, Home | End));
            }
            (false, m, false, Insert) if m == ctrl => self.intents.push(Intent::Cmd(Cmd::Copy)),
            (false, Modifiers::NONE, true, Insert) => {
                self.intents.push(Intent::Cmd(Cmd::RequestPaste))
            }
            (false, Modifiers::NONE, true, Delete) => self.intents.push(Intent::Cmd(Cmd::Cut)),
            (false, m, true, V) if m == ctrl => self.intents.push(Intent::Cmd(Cmd::RequestPaste)),
            _ => return false,
        }
        ctx.request_repaint();
        true
    }
}
