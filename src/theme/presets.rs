use super::{blend, hex, Palette, Scheme};
use egui::Color32;

impl Palette {
    pub(crate) fn preset(name: &str) -> Self {
        let mut p = Self::new(match name {
            "light" | "Light" | "paper" => Scheme::Light,
            _ => Scheme::Dark,
        });
        let (
            bg,
            fg,
            bar,
            panel,
            accent,
            selection,
            comment,
            keyword,
            string,
            number,
            support,
            entity,
        ) = match name {
            "midnight" => (
                0x101524, 0xe2e8ff, 0x090d18, 0x171f34, 0x8adfff, 0x354971, 0x94a4c6, 0xf49ace,
                0xa2e7bf, 0xffcc85, 0x9ebaff, 0x7adbd9,
            ),
            "forest" => (
                0x172622, 0xe1eee3, 0x0d1917, 0x20332d, 0xf1c776, 0x365950, 0x92b5a7, 0xf59f8c,
                0xc9df86, 0xe9c58e, 0x91c5ef, 0x80e1c3,
            ),
            "paper" => (
                0xfffbef, 0x352f27, 0xe4dcc9, 0xf5efdf, 0xa13727, 0xc8dfdf, 0x736958, 0x97315b,
                0x32683a, 0x944810, 0x285790, 0x006862,
            ),
            _ => return p,
        };
        p.background = hex(bg);
        p.foreground = hex(fg);
        p.caret = hex(accent);
        p.selection = hex(selection);
        p.selection_inactive = blend(p.selection, 0.62, p.background);
        p.selection_border = blend(p.foreground, 0.35, p.selection);
        p.selection_match_border = p.caret;
        p.highlight_line = blend(p.foreground, 0.06, p.background);
        p.gutter_bg = hex(panel);
        p.gutter_fg = hex(comment);
        p.ruler = blend(p.foreground, 0.23, p.background);
        p.indent_guide = blend(p.foreground, 0.15, p.background);
        p.tab_bar_bg = hex(bar);
        p.tab_active_bg = p.background;
        p.tab_fg = p.foreground;
        p.tab_fg_dim = blend(p.foreground, 0.8, p.tab_bar_bg);
        p.side_bar_bg = hex(panel);
        p.panel_bg = hex(panel);
        p.overlay_bg = hex(panel);
        p.widget_bg = p.background;
        p.side_bar_fg = p.foreground;
        p.panel_fg = p.foreground;
        p.overlay_fg = p.foreground;
        p.widget_fg = p.foreground;
        p.widget_button = blend(p.foreground, 0.09, p.panel_bg);
        p.widget_button_hover = blend(p.foreground, 0.16, p.panel_bg);
        p.widget_button_active = p.selection;
        p.border = blend(p.foreground, 0.2, p.background);
        p.text_dim = hex(comment);
        p.comment = hex(comment);
        p.keyword = hex(keyword);
        p.string = hex(string);
        p.number = hex(number);
        p.support = hex(support);
        p.entity = hex(entity);
        p.invalid = p.keyword;
        p
    }

    pub(crate) fn configured(settings: &crate::prefs::Settings) -> Self {
        let mut palette = Self::preset(&settings.theme);
        for (key, _, color) in palette.colors() {
            if let Some(value) = settings
                .ui_colors
                .get(key)
                .and_then(|s| Color32::from_hex(s).ok())
            {
                *color = value;
            }
        }
        palette
    }

    pub(crate) fn colors(&mut self) -> [(&'static str, &'static str, &mut Color32); 37] {
        [
            (
                "background",
                "settings-color-background",
                &mut self.background,
            ),
            (
                "foreground",
                "settings-color-foreground",
                &mut self.foreground,
            ),
            ("caret", "settings-color-caret", &mut self.caret),
            ("gutter_bg", "settings-color-gutter-bg", &mut self.gutter_bg),
            ("gutter_fg", "settings-color-gutter-fg", &mut self.gutter_fg),
            ("selection", "settings-color-selection", &mut self.selection),
            (
                "selection_inactive",
                "settings-color-selection-inactive",
                &mut self.selection_inactive,
            ),
            (
                "selection_border",
                "settings-color-selection-border",
                &mut self.selection_border,
            ),
            (
                "selection_match_border",
                "settings-color-selection-match-border",
                &mut self.selection_match_border,
            ),
            (
                "find_match",
                "settings-color-find-match",
                &mut self.find_match,
            ),
            (
                "find_staged",
                "settings-color-find-staged",
                &mut self.find_staged,
            ),
            ("bracket", "settings-color-bracket", &mut self.bracket),
            (
                "tab_bar_bg",
                "settings-color-tab-bar-bg",
                &mut self.tab_bar_bg,
            ),
            (
                "tab_active_bg",
                "settings-color-tab-active-bg",
                &mut self.tab_active_bg,
            ),
            (
                "tab_fg_dim",
                "settings-color-tab-fg-dim",
                &mut self.tab_fg_dim,
            ),
            ("tab_fg", "settings-color-tab-fg", &mut self.tab_fg),
            (
                "side_bar_bg",
                "settings-color-side-bar-bg",
                &mut self.side_bar_bg,
            ),
            (
                "side_bar_fg",
                "settings-color-side-bar-fg",
                &mut self.side_bar_fg,
            ),
            ("panel_bg", "settings-color-panel-bg", &mut self.panel_bg),
            ("panel_fg", "settings-color-panel-fg", &mut self.panel_fg),
            (
                "overlay_bg",
                "settings-color-overlay-bg",
                &mut self.overlay_bg,
            ),
            (
                "overlay_fg",
                "settings-color-overlay-fg",
                &mut self.overlay_fg,
            ),
            ("widget_bg", "settings-color-widget-bg", &mut self.widget_bg),
            ("widget_fg", "settings-color-widget-fg", &mut self.widget_fg),
            (
                "widget_button",
                "settings-color-widget-button",
                &mut self.widget_button,
            ),
            (
                "widget_button_hover",
                "settings-color-widget-button-hover",
                &mut self.widget_button_hover,
            ),
            (
                "widget_button_active",
                "settings-color-widget-button-active",
                &mut self.widget_button_active,
            ),
            ("border", "settings-color-border", &mut self.border),
            ("text_dim", "settings-color-text-dim", &mut self.text_dim),
            (
                "minimap_viewport",
                "settings-color-minimap-viewport",
                &mut self.minimap_viewport,
            ),
            ("comment", "settings-color-comment", &mut self.comment),
            ("keyword", "settings-color-keyword", &mut self.keyword),
            ("string", "settings-color-string", &mut self.string),
            ("number", "settings-color-number", &mut self.number),
            ("support", "settings-color-support", &mut self.support),
            ("entity", "settings-color-entity", &mut self.entity),
            ("invalid", "settings-color-invalid", &mut self.invalid),
        ]
    }
}

#[test]
fn overrides_survive_preset_changes_and_reset_to_the_selected_palette() {
    let mut settings = crate::prefs::Settings::default();
    settings.ui_colors.insert("caret".into(), "#1284AB".into());
    for name in ["midnight", "forest", "paper"] {
        settings.theme = name.into();
        let p = Palette::configured(&settings);
        assert_eq!(p.caret, hex(0x1284ab));
        assert_ne!(p.background, Palette::new(p.appearance).background);
    }
    settings.ui_colors.clear();
    assert_eq!(
        Palette::configured(&settings).caret,
        Palette::preset("paper").caret
    );
}
