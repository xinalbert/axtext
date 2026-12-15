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
        for (key, _, _, color) in palette.colors() {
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

    pub(crate) fn colors(
        &mut self,
    ) -> [(&'static str, &'static str, &'static str, &mut Color32); 37] {
        [
            (
                "background",
                "Editor background",
                "编辑区背景",
                &mut self.background,
            ),
            (
                "foreground",
                "Editor text",
                "编辑区文字",
                &mut self.foreground,
            ),
            ("caret", "Caret and accent", "光标与强调色", &mut self.caret),
            (
                "gutter_bg",
                "Gutter background",
                "行号区背景",
                &mut self.gutter_bg,
            ),
            ("gutter_fg", "Line numbers", "行号", &mut self.gutter_fg),
            ("selection", "Selection", "选区", &mut self.selection),
            (
                "selection_inactive",
                "Inactive selection",
                "非活动选区",
                &mut self.selection_inactive,
            ),
            (
                "selection_border",
                "Selection border",
                "选区边框",
                &mut self.selection_border,
            ),
            (
                "selection_match_border",
                "Matching selections",
                "相同文本边框",
                &mut self.selection_match_border,
            ),
            (
                "find_match",
                "Search match",
                "搜索匹配",
                &mut self.find_match,
            ),
            (
                "find_staged",
                "Current match",
                "当前匹配",
                &mut self.find_staged,
            ),
            ("bracket", "Brackets", "括号", &mut self.bracket),
            ("tab_bar_bg", "Tab bar", "标签栏背景", &mut self.tab_bar_bg),
            (
                "tab_active_bg",
                "Active tab",
                "活动标签背景",
                &mut self.tab_active_bg,
            ),
            (
                "tab_fg_dim",
                "Inactive tab text",
                "非活动标签文字",
                &mut self.tab_fg_dim,
            ),
            ("tab_fg", "Interface text", "界面文字", &mut self.tab_fg),
            (
                "side_bar_bg",
                "Sidebar background",
                "侧栏背景",
                &mut self.side_bar_bg,
            ),
            (
                "side_bar_fg",
                "Sidebar text",
                "侧栏文字",
                &mut self.side_bar_fg,
            ),
            (
                "panel_bg",
                "Panel background",
                "面板背景",
                &mut self.panel_bg,
            ),
            ("panel_fg", "Panel text", "面板文字", &mut self.panel_fg),
            (
                "overlay_bg",
                "Popup background",
                "弹窗背景",
                &mut self.overlay_bg,
            ),
            ("overlay_fg", "Popup text", "弹窗文字", &mut self.overlay_fg),
            (
                "widget_bg",
                "Input background",
                "输入框背景",
                &mut self.widget_bg,
            ),
            ("widget_fg", "Input text", "输入框文字", &mut self.widget_fg),
            ("widget_button", "Button", "按钮", &mut self.widget_button),
            (
                "widget_button_hover",
                "Hovered button",
                "按钮悬停",
                &mut self.widget_button_hover,
            ),
            (
                "widget_button_active",
                "Pressed button",
                "按钮按下",
                &mut self.widget_button_active,
            ),
            ("border", "Borders", "边框", &mut self.border),
            ("text_dim", "Secondary text", "次要文字", &mut self.text_dim),
            (
                "minimap_viewport",
                "Minimap viewport",
                "缩略图视口",
                &mut self.minimap_viewport,
            ),
            ("comment", "Comments", "注释", &mut self.comment),
            ("keyword", "Keywords", "关键字", &mut self.keyword),
            ("string", "Strings", "字符串", &mut self.string),
            ("number", "Numbers", "数字", &mut self.number),
            ("support", "Built-ins", "内置符号", &mut self.support),
            ("entity", "Entities", "实体名称", &mut self.entity),
            ("invalid", "Errors", "错误", &mut self.invalid),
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
