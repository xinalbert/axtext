use super::{App, Tab};
use crate::buffer::Buffer;
use egui::{Context, Pos2, Rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub(crate) enum Direction {
    Right,
    Down,
}

#[derive(Clone, Copy)]
pub(crate) struct Pane {
    pub bounds: Rect,
    pub text: Rect,
    pub minimap: Rect,
    pub wrap_width: f32,
    pub doc_height: f32,
}

impl Default for Pane {
    fn default() -> Self {
        Self {
            bounds: Rect::NOTHING,
            text: Rect::NOTHING,
            minimap: Rect::NOTHING,
            wrap_width: 0.0,
            doc_height: 0.0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, serde::Deserialize, serde::Serialize)]
pub(crate) struct SavedSplit {
    direction: Direction,
    tabs: [u64; 2],
    fraction: f32,
}

pub(crate) struct Split {
    pub direction: Direction,
    pub tabs: [u64; 2],
    pub active: usize,
    pub fraction: f32,
    pub panes: [Pane; 2],
}

impl Split {
    pub(crate) fn new(direction: Direction, tabs: [u64; 2], active: usize) -> Self {
        Self {
            direction,
            tabs,
            active,
            fraction: 0.5,
            panes: [Pane::default(); 2],
        }
    }

    pub(super) fn snapshot(&self) -> SavedSplit {
        SavedSplit {
            direction: self.direction,
            tabs: self.tabs,
            fraction: self.fraction,
        }
    }

    pub(super) fn restore(saved: SavedSplit, tabs: &[Tab], current: usize) -> Option<Self> {
        if saved.tabs[0] == saved.tabs[1]
            || !saved
                .tabs
                .iter()
                .all(|id| tabs.iter().any(|tab| tab.id == *id))
        {
            return None;
        }
        let active = usize::from(tabs.get(current).is_some_and(|tab| tab.id == saved.tabs[1]));
        let mut split = Self::new(saved.direction, saved.tabs, active);
        split.fraction = saved.fraction.clamp(0.1, 0.9);
        Some(split)
    }
}

impl App {
    pub(crate) fn split_editor(&mut self, direction: Direction, ctx: &Context) {
        self.sync_split();
        if let Some(split) = &mut self.split {
            split.direction = direction;
        } else {
            let first = self.tabs[self.cur].id;
            let other = self
                .tabs
                .iter()
                .rev()
                .find(|tab| tab.id != first && !self.is_settings_tab(tab.id))
                .map(|tab| tab.id);
            let second = other.unwrap_or_else(|| {
                let tab = Tab::new(Buffer::untitled(&self.settings));
                let id = tab.id;
                self.tabs.push(tab);
                id
            });
            self.split = Some(Split::new(direction, [first, second], 0));
            self.activate_split_pane(1, ctx);
            self.refresh_side();
        }
        ctx.request_repaint();
    }

    pub(crate) fn sync_split(&mut self) {
        self.sync_settings_panel();
        if let Some(tab) = self.tabs.get(self.cur).filter(|tab| self.is_settings_tab(tab.id)) {
            let current = tab.id;
            if self.split.as_ref().is_some_and(|split| {
                !split.tabs.iter().all(|id| self.tabs.iter().any(|tab| tab.id == *id))
            }) {
                self.split = None;
            }
            if let Some(split) = self.visible_split_mut() {
                split.active = usize::from(current == split.tabs[1]);
            }
            return;
        }
        if self.tabs.is_empty() {
            self.split = None;
            self.apply_pane_geometry(Default::default());
            return;
        }
        let Some(split) = &mut self.split else { return };
        let current = self.tabs[self.cur].id;
        let previous = split.active;
        if let Some(pane) = split.tabs.iter().position(|tab| *tab == current) {
            split.active = pane;
        } else {
            split.tabs[split.active] = current;
        }
        if !self
            .tabs
            .iter()
            .any(|tab| tab.id == split.tabs[1 - split.active])
        {
            self.split = None;
        } else if split.active != previous {
            let geometry = split.panes[split.active];
            self.apply_pane_geometry(geometry);
        }
    }

    pub(crate) fn activate_split_pane(&mut self, pane: usize, ctx: &Context) {
        let Some(split) = self.visible_split() else { return };
        let Some(index) = self.tabs.iter().position(|tab| tab.id == split.tabs[pane]) else {
            return;
        };
        if self.cur != index {
            self.cur = index;
            self.dragging = false;
            self.click_count = 0;
            self.cancel_composition();
        }
        let split = self.visible_split_mut().expect("active split");
        split.active = pane;
        let geometry = split.panes[pane];
        self.apply_pane_geometry(geometry);
        self.layout_dirty = true;
        self.focus_editor(ctx);
    }

    pub(super) fn activate_pane_at(&mut self, pos: Pos2, ctx: &Context) {
        if let Some(split) = self.visible_split() {
            if let Some(pane) = split
                .panes
                .iter()
                .position(|pane| pane.bounds.contains(pos))
            {
                if pane != split.active {
                    self.activate_split_pane(pane, ctx);
                }
            }
        }
    }

    pub(super) fn scroll_inactive_pane(
        &mut self,
        pos: Pos2,
        delta: egui::Vec2,
        unit: egui::MouseWheelUnit,
    ) -> bool {
        let Some(split) = self.visible_split() else {
            return false;
        };
        let inactive = 1 - split.active;
        let pane = split.panes[inactive];
        let id = split.tabs[inactive];
        if !pane.text.contains(pos) && !pane.minimap.contains(pos) {
            return false;
        }
        let Some(tab) = self
            .tabs
            .iter_mut()
            .find(|tab| tab.id == id)
        else {
            return false;
        };
        let scale = match unit {
            egui::MouseWheelUnit::Point => egui::Vec2::splat(1.0),
            egui::MouseWheelUnit::Line => egui::vec2(self.glyph_w * 3.0, self.row_h * 3.0),
            egui::MouseWheelUnit::Page => pane.text.size(),
        };
        let speed = if self.settings.scroll_speed > 0.0 {
            self.settings.scroll_speed
        } else {
            1.0
        };
        let max_y = (pane.doc_height - pane.text.height()).max(0.0);
        tab.buf.scroll_y = (tab.buf.scroll_y - delta.y * scale.y * speed).clamp(0.0, max_y);
        if !self.settings.wrap_enabled() || tab.buf.fast_layout {
            let max_x = (tab.doc.widest_col() as f32 * self.glyph_w - pane.wrap_width).max(0.0);
            tab.buf.scroll_x = (tab.buf.scroll_x - delta.x * scale.x * speed).clamp(0.0, max_x);
        }
        true
    }

    pub(crate) fn apply_pane_geometry(&mut self, geometry: Pane) {
        self.reg.text = geometry.text;
        self.reg.minimap = geometry.minimap;
        self.doc_height = geometry.doc_height;
        self.wrap_width = geometry.wrap_width;
    }
}
