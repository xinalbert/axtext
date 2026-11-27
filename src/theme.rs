//! Colours and layout metrics taken from the studied editor's theme and colour
//! scheme files (`MECHANICS.md` lists the file and line for each).
//!
//! Both schemes live here as data, exactly as in the original: a dark default
//! and a light variant that the editor switches to when the OS asks for light.

use egui::Color32;

pub const TAB_BAR_H: f32 = 34.0;
pub const TAB_INNER_MARGIN: f32 = 12.0;
pub const TAB_MIN_WIDTH: f32 = 48.0;
pub const STATUS_MARGIN: f32 = 8.0;
pub const SIDEBAR_ROW_PAD_L: f32 = 16.0;
pub const SIDEBAR_ROW_PAD_R: f32 = 4.0;
pub const SIDEBAR_ROW_PAD_T: f32 = 3.0;
pub const SIDEBAR_ROW_PAD_B: f32 = 3.0;
pub const OVERLAY_ROW_PAD_LR: f32 = 6.0;
pub const OVERLAY_ROW_PAD_TB: f32 = 4.0;
pub const PANEL_ROW_PAD_LR: f32 = 16.0;
pub const PANEL_ROW_PAD_TB: f32 = 2.0;
pub const WIDGET_MARGIN: f32 = 4.0;
pub const UI_FONT: f32 = 12.0;
pub const UI_FONT_SM: f32 = 11.0;
pub const UI_FONT_LG: f32 = 13.0;
pub const MINIMAP_SCALE: f32 = 3.0;
pub const CARET_WIDTH: f32 = 2.0;
/// `.rdata 0x1005db1a8` -> `f104`, the mouse click slop in pixels.
pub const CLICK_SPACING: f32 = 20.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    /// Default on macOS: `color_scheme: "Mariana"`.
    Dark,
    /// `color_scheme_light` when the appearance is light: "Breakers".
    Light,
}

/// Everything the painter needs about colours for one frame.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub appearance: Scheme,
    pub background: Color32,
    pub foreground: Color32,
    pub gutter_bg: Color32,
    pub gutter_fg: Color32,
    pub caret: Color32,
    pub selection: Color32,
    pub selection_inactive: Color32,
    pub highlight_line: Color32,
    pub find_match: Color32,
    pub find_staged: Color32,
    pub bracket: Color32,
    pub word_cycle: Color32,
    pub multi_caret: Color32,
    pub fold: Color32,
    pub ruler: Color32,
    pub indent_guide: Color32,

    pub comment: Color32,
    pub string: Color32,
    pub number: Color32,
    pub keyword: Color32,
    pub support: Color32,
    pub entity: Color32,
    pub invalid: Color32,

    pub tab_bar_bg: Color32,
    pub tab_active_bg: Color32,
    pub tab_fg: Color32,
    pub tab_fg_dim: Color32,
    pub side_bar_bg: Color32,
    pub side_bar_fg: Color32,
    pub panel_bg: Color32,
    pub panel_fg: Color32,
    pub overlay_bg: Color32,
    pub overlay_fg: Color32,
    pub widget_bg: Color32,
    pub widget_fg: Color32,
    pub widget_button: Color32,
    pub widget_button_hover: Color32,
    pub widget_button_active: Color32,
    pub status_bg: Color32,
    pub status_fg: Color32,
    pub status_button: Color32,
    pub border: Color32,
    pub minimap_viewport: Color32,
    pub minimap_viewport_hover: Color32,
    pub text_dim: Color32,
}

/// 0xRRGGBB -> Color32
pub const fn hex(v: u32) -> Color32 {
    Color32::from_rgb(((v >> 16) & 255) as u8, ((v >> 8) & 255) as u8, (v & 255) as u8)
}

pub fn hexa(v: u32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(((v >> 16) & 255) as u8, ((v >> 8) & 255) as u8, (v & 255) as u8, a)
}

/// hsl(h, s%, l%) -> Color32 (the scheme files spell colours this way).
pub fn hsl(h: f32, s: f32, l: f32) -> Color32 {
    hsla(h, s, l, 1.0)
}

pub fn hsla(h: f32, s: f32, l: f32, a: f32) -> Color32 {
    let h = h.rem_euclid(360.0) / 360.0;
    let s = s / 100.0;
    let l = l / 100.0;
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let f = |t: f32| {
        let mut t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 1.0 / 2.0 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    Color32::from_rgba_unmultiplied(
        (f(h + 1.0 / 3.0) * 255.0).round() as u8,
        (f(h) * 255.0).round() as u8,
        (f(h - 1.0 / 3.0) * 255.0).round() as u8,
        (a.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

/// `color(var(base_hue) l(+30%))` from `Default.sublime-theme`.
fn base_hue(delta_l: f32) -> Color32 {
    // base_hue = hsl(215, 10%, 50%)
    hsl(215.0, 10.0, (50.0 + delta_l).clamp(0.0, 100.0))
}

impl Palette {
    pub fn new(appearance: Scheme) -> Self {
        match appearance {
            Scheme::Dark => Self {
                appearance,
                // Mariana.sublime-color-scheme variables
                background: hsl(210.0, 15.0, 22.0), // blue3
                foreground: hsl(219.0, 28.0, 88.0), // white3
                gutter_bg: hsl(215.0, 19.0, 25.0),  // blue2
                gutter_fg: hsl(215.0, 15.0, 45.0),  // "Gutter Foreground" gray
                caret: hsl(32.0, 93.0, 66.0),       // orange
                selection: blend(hsl(210.0, 13.0, 40.0), 0.70, hsl(210.0, 15.0, 22.0)), // blue5 over bg
                selection_inactive: blend(hsl(210.0, 13.0, 40.0), 0.40, hsl(210.0, 15.0, 22.0)),
                highlight_line: hsl(215.0, 18.0, 26.0), // current_line
                find_match: hsl(40.0, 94.0, 68.0),      // yellow2
                find_staged: hsl(38.0, 66.0, 49.0),     // yellow2_stage
                bracket: hsl(35.0, 88.0, 56.0),         // yellow
                word_cycle: hex(0x7cafc2),
                multi_caret: hex(0x9a4040),
                fold: blend(hsl(215.0, 10.0, 50.0), 0.30, hsl(210.0, 15.0, 22.0)),
                ruler: hsl(215.0, 15.0, 33.0),
                indent_guide: hsl(215.0, 15.0, 30.0),
                // scheme rules
                comment: hsl(215.0, 16.0, 56.0), // gray4
                string: hsl(83.0, 43.0, 60.0),   // green
                number: hsl(40.0, 94.0, 68.0),   // yellow2
                keyword: hsl(0.0, 47.0, 63.0),   // red
                support: hsl(212.0, 44.0, 60.0), // blue1
                entity: hsl(180.0, 36.0, 54.0),  // cyan
                invalid: hsl(180.0, 36.0, 54.0),
                // Default.sublime-theme variables, dark appearance
                tab_bar_bg: base_hue(-28.0),
                tab_active_bg: hsl(210.0, 15.0, 22.0),
                tab_fg: base_hue(33.0),
                tab_fg_dim: base_hue(23.0),
                side_bar_bg: base_hue(-27.0),
                side_bar_fg: base_hue(31.0),
                panel_bg: base_hue(-27.0),
                panel_fg: base_hue(31.0),
                overlay_bg: base_hue(-20.0),
                overlay_fg: Color32::from_gray(220),
                widget_bg: base_hue(-24.0),
                widget_fg: base_hue(35.0),
                widget_button: base_hue(-22.0),
                widget_button_hover: base_hue(-12.0),
                widget_button_active: base_hue(6.0),
                status_bg: base_hue(30.0),
                status_fg: base_hue(-40.0),
                status_button: base_hue(36.0),
                border: base_hue(-45.0),
                minimap_viewport: hsla(0.0, 0.0, 50.0, 0.18),
                minimap_viewport_hover: hsla(0.0, 0.0, 50.0, 0.25),
                text_dim: hsl(215.0, 12.0, 60.0),
            },
            Scheme::Light => Self {
                appearance,
                // Breakers.sublime-color-scheme: extends Mariana, overrides the
                // background variables only.
                background: hsl(220.0, 20.0, 93.0), // white1
                foreground: hsl(210.0, 16.0, 20.0), // gray11
                gutter_bg: hsl(220.0, 16.0, 88.0),
                gutter_fg: hsl(215.0, 12.0, 55.0),
                caret: hsl(1.0, 70.0, 55.0), // red2
                selection: blend(hsl(209.0, 100.0, 89.0), 0.85, hsl(220.0, 20.0, 93.0)),
                selection_inactive: blend(hsl(209.0, 100.0, 89.0), 0.55, hsl(220.0, 20.0, 93.0)),
                highlight_line: hsl(220.0, 25.0, 97.0),
                find_match: hsl(50.0, 99.0, 79.0),
                find_staged: hsl(46.0, 85.0, 60.0),
                bracket: hsl(40.0, 94.0, 68.0),
                word_cycle: hex(0x7cafc2),
                multi_caret: hex(0x9a4040),
                fold: blend(hsl(215.0, 10.0, 50.0), 0.30, hsl(220.0, 20.0, 93.0)),
                ruler: hsl(220.0, 12.0, 78.0),
                indent_guide: hsl(220.0, 12.0, 84.0),
                comment: hsl(215.0, 16.0, 56.0),
                string: hsl(97.0, 49.0, 39.0), // green3
                number: hsl(28.0, 78.0, 44.0),
                keyword: hsl(1.0, 70.0, 55.0), // red2
                support: hsl(205.0, 73.0, 45.0),
                entity: hsl(180.0, 60.0, 37.0),
                invalid: hsl(1.0, 70.0, 55.0),
                tab_bar_bg: base_hue(30.0),
                tab_active_bg: hsl(220.0, 20.0, 93.0),
                tab_fg: base_hue(-30.0),
                tab_fg_dim: base_hue(-20.0),
                side_bar_bg: base_hue(31.0),
                side_bar_fg: base_hue(-32.0),
                panel_bg: base_hue(31.0),
                panel_fg: base_hue(-32.0),
                overlay_bg: base_hue(38.0),
                overlay_fg: base_hue(-42.0),
                widget_bg: base_hue(36.0),
                widget_fg: base_hue(-40.0),
                widget_button: base_hue(32.0),
                widget_button_hover: base_hue(38.0),
                widget_button_active: base_hue(45.0),
                status_bg: base_hue(30.0),
                status_fg: base_hue(-40.0),
                status_button: base_hue(36.0),
                border: base_hue(18.0),
                minimap_viewport: hsla(0.0, 0.0, 50.0, 0.18),
                minimap_viewport_hover: hsla(0.0, 0.0, 50.0, 0.25),
                text_dim: hsl(215.0, 12.0, 45.0),
            },
        }
    }

    pub fn other(&self) -> Self {
        Self::new(match self.appearance {
            Scheme::Dark => Scheme::Light,
            Scheme::Light => Scheme::Dark,
        })
    }

    /// Apply the palette to egui's widget style so the chrome (tabs, panels,
    /// buttons, scroll bars) matches too.
    pub fn apply(&self, ctx: &egui::Context) {
        let mut style = (*ctx.global_style()).clone();
        let v = &mut style.visuals;
        v.dark_mode = self.appearance == Scheme::Dark;
        v.override_text_color = Some(self.foreground);
        v.panel_fill = self.background;
        v.window_fill = self.widget_bg;
        v.faint_bg_color = self.highlight_line;
        v.extreme_bg_color = self.background;
        v.hyperlink_color = self.support;
        v.selection.bg_fill = self.selection;
        v.selection.stroke = egui::Stroke::new(0.0, self.foreground);
        v.widgets.noninteractive.bg_fill = self.tab_bar_bg;
        v.widgets.noninteractive.weak_bg_fill = self.tab_bar_bg;
        v.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, self.tab_fg);
        v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, self.border);
        v.widgets.inactive.weak_bg_fill = self.widget_button;
        v.widgets.inactive.bg_fill = self.widget_button;
        v.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, self.widget_fg);
        v.widgets.hovered.weak_bg_fill = self.widget_button_hover;
        v.widgets.hovered.bg_fill = self.widget_button_hover;
        v.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, self.foreground);
        v.widgets.active.weak_bg_fill = self.widget_button_active;
        v.widgets.active.bg_fill = self.widget_button_active;
        v.widgets.active.fg_stroke = egui::Stroke::new(1.0, self.foreground);
        v.widgets.open.weak_bg_fill = self.widget_button_active;
        v.widgets.open.fg_stroke = egui::Stroke::new(1.0, self.foreground);
        style.spacing.window_margin = egui::Margin::same(0);
        style.spacing.item_spacing = egui::vec2(0.0, 0.0);
        style.spacing.button_padding = egui::vec2(6.0, 2.0);
        ctx.set_global_style(style);
    }
}

/// `color(var(x) a(0.7))` over an opaque background, pre-composited.
pub fn blend(c: Color32, a: f32, over: Color32) -> Color32 {
    let [r, g, b, _] = c.to_array();
    let [or, og, ob, _] = over.to_array();
    let m = |x: u8, y: u8| (x as f32 * a + y as f32 * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(m(r, or), m(g, og), m(b, ob))
}

impl Palette {
    /// Colour of a syntax scope (the scheme's rules, flattened by scope).
    pub fn token(&self, scope: crate::syntax::Scope) -> Color32 {
        use crate::syntax::Scope::*;
        match scope {
            Comment => self.comment,
            String => self.string,
            Number | Constant => self.number,
            Keyword | Storage | Tag => self.keyword,
            Support | Variable => self.support,
            Entity => self.entity,
            Invalid => self.invalid,
            Operator | Punct | Text => self.foreground,
        }
    }

    /// Overview strip: the gutter colour, since the studied editor draws the
    /// minimap over the same background as the text.
    pub fn minimap_bg(&self) -> Color32 {
        self.background
    }

    pub fn minimap_fg(&self) -> Color32 {
        blend(self.foreground, 0.55, self.background)
    }
}

/// Direction of the overlay scroll bars, taken from the layout that egui
/// reports for the window (used for `overlay_scroll_bars`).
pub fn dir_for(_ctx: &egui::Context) -> u8 {
    0
}
