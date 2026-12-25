//! Colours and layout metrics taken from the studied editor's theme and colour
//! scheme files (`MECHANICS.md` lists the file and line for each).
//!
//! Both schemes live here as data, exactly as in the original: a dark default
//! and a light variant that the editor switches to when the OS asks for light.

use egui::Color32;

pub const TAB_BAR_H: f32 = 34.0;
pub const TITLE_DRAG_WIDTH: f32 = 64.0;
pub const TITLE_LEADING_DRAG_WIDTH: f32 = 32.0;
pub const TAB_INNER_MARGIN: f32 = 12.0;
pub const TAB_MIN_WIDTH: f32 = 48.0;
pub const STATUS_MARGIN: f32 = 8.0;
pub const ACTIVITY_BAR_WIDTH: f32 = 44.0;
pub const SIDEBAR_DEFAULT_WIDTH: f32 = 240.0;
pub const SIDEBAR_MIN_WIDTH: f32 = 120.0;
pub const SIDEBAR_MAX_WIDTH: f32 = 480.0;
pub const SIDEBAR_MAX_FRACTION: f32 = 0.6;
pub const SIDEBAR_ROW_HEIGHT: f32 = 24.0;
pub const SIDEBAR_INDENT: f32 = 12.0;
pub const UI_FONT: f32 = 12.0;
pub const UI_FONT_SM: f32 = 11.0;
pub const CARET_WIDTH: f32 = 2.0;
pub const SELECTION_RADIUS: f32 = 3.0;
pub const SELECTION_BORDER_WIDTH: f32 = 1.0;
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub appearance: Scheme,
    pub background: Color32,
    pub foreground: Color32,
    pub gutter_bg: Color32,
    pub gutter_fg: Color32,
    pub caret: Color32,
    pub selection: Color32,
    pub selection_inactive: Color32,
    pub selection_border: Color32,
    pub selection_match_border: Color32,
    pub highlight_line: Color32,
    pub find_match: Color32,
    pub find_staged: Color32,
    pub bracket: Color32,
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
    pub border: Color32,
    pub minimap_viewport: Color32,
    pub text_dim: Color32,
}

/// 0xRRGGBB -> Color32
pub const fn hex(v: u32) -> Color32 {
    Color32::from_rgb(((v >> 16) & 255) as u8, ((v >> 8) & 255) as u8, (v & 255) as u8)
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
        let t = t.rem_euclid(1.0);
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

mod presets;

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
                selection_border: hex(0x657585),
                selection_match_border: hex(0x8298ad),
                highlight_line: hsl(215.0, 18.0, 26.0), // current_line
                find_match: hsl(40.0, 94.0, 68.0),      // yellow2
                find_staged: hsl(38.0, 66.0, 49.0),     // yellow2_stage
                bracket: hsl(35.0, 88.0, 56.0),         // yellow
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
                tab_bar_bg: hex(0x4b5563),
                tab_active_bg: hsl(210.0, 15.0, 22.0),
                tab_fg: base_hue(33.0),
                tab_fg_dim: base_hue(29.0),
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
                border: base_hue(-45.0),
                minimap_viewport: hsla(0.0, 0.0, 50.0, 0.18),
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
                selection_border: hex(0x92abc4),
                selection_match_border: hex(0x5d768f),
                highlight_line: hsl(220.0, 25.0, 97.0),
                find_match: hsl(50.0, 99.0, 79.0),
                find_staged: hsl(46.0, 85.0, 60.0),
                bracket: hsl(40.0, 94.0, 68.0),
                ruler: hsl(220.0, 12.0, 78.0),
                indent_guide: hsl(220.0, 12.0, 84.0),
                comment: hsl(215.0, 16.0, 56.0),
                string: hsl(97.0, 49.0, 39.0), // green3
                number: hsl(28.0, 78.0, 44.0),
                keyword: hsl(1.0, 70.0, 55.0), // red2
                support: hsl(205.0, 73.0, 45.0),
                entity: hsl(180.0, 60.0, 37.0),
                invalid: hsl(1.0, 70.0, 55.0),
                tab_bar_bg: hex(0xbcc3cc),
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
                border: base_hue(18.0),
                minimap_viewport: hsla(0.0, 0.0, 50.0, 0.18),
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
        self.style_popup(&mut style);
        ctx.set_global_style(style);
    }

    fn style_popup(self, style: &mut egui::Style) {
        style.visuals.window_fill = self.overlay_bg;
        style.visuals.window_stroke = egui::Stroke::new(1.0, self.border);
        style.visuals.menu_corner_radius = egui::CornerRadius::same(8);
        style.visuals.popup_shadow = egui::Shadow {
            offset: [0, 4],
            blur: 16,
            spread: 0,
            color: Color32::from_black_alpha(64),
        };
        style.spacing.menu_margin = egui::Margin::same(6);
    }

    pub(crate) fn popup_frame(self, style: &egui::Style, margin: egui::Margin) -> egui::Frame {
        egui::Frame::popup(style)
            .fill(self.overlay_bg)
            .stroke(egui::Stroke::new(1.0, self.border))
            .inner_margin(margin)
    }

    pub(crate) fn menu_style(self) -> impl Fn(&mut egui::Style) {
        move |style| {
            self.style_popup(style);
            egui::containers::menu::menu_style(style);
            style.visuals.override_text_color = Some(self.overlay_fg);
            style.visuals.widgets.hovered.weak_bg_fill = self.widget_button_hover;
            style.visuals.widgets.active.weak_bg_fill = self.widget_button_active;
            style.visuals.widgets.open.weak_bg_fill = self.widget_button_active;
            style.spacing.button_padding = egui::vec2(8.0, 4.0);
            style.spacing.item_spacing.y = 2.0;
        }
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
            Added => self.diff_added(),
            Removed => self.diff_removed(),
            Changed => self.number,
            Operator | Punct | Text => self.foreground,
        }
    }

    pub fn diff_added(&self) -> Color32 {
        hex(if self.appearance == Scheme::Dark {
            0xa6da95
        } else {
            0x247234
        })
    }

    pub fn diff_removed(&self) -> Color32 {
        hex(if self.appearance == Scheme::Dark {
            0xf38ba8
        } else {
            0xad2336
        })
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
