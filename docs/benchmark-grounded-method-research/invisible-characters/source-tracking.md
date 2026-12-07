# 隐藏字符显示设置来源

访问日期：2026-12-07。需求为原生 egui 编辑器提供按范围和字符类型配置的可见标记，保留文件内容与准确命中。没有直接比较本交互正确性的公开 benchmark，本轮采用官方设置和源代码作为代理证据。

| source | source type | query/path | date/access date | status | included/excluded reason | evidence use |
| --- | --- | --- | --- | --- | --- | --- |
| [VS Code editorOptions.ts](https://github.com/microsoft/vscode/blob/main/src/vs/editor/common/config/editorOptions.ts) | 官方源码 main 分支，访问时版本 | renderWhitespace、renderControlCharacters | 2026-12-07 | 已读／纳入 | 直接给出模式语义与默认值 | none／selection／boundary／trailing／all；boundary 排除词间单个空格，控制字符独立开关 |
| [VS Code viewLineRenderer.ts](https://github.com/microsoft/vscode/blob/main/src/vs/editor/common/viewLayout/viewLineRenderer.ts) | 官方源码 main 分支，访问时版本 | isControlCharacter、renderControlCharacters | 2026-12-07 | 已读／纳入 | 说明控制字符的显示转换 | 可视化 C0／DEL 和方向格式字符，维护原字符到显示位置映射 |
| [Sublime Settings](https://www.sublimetext.com/docs/settings.html) | 官方文档及本机官方应用 Default.sublime-package | Preferences.sublime-settings: draw_white_space、draw_unicode_white_space、draw_unicode_bidi、control_character_style | 2026-12-07 | 已读／纳入 | 在线页面说明设置层级，实际细项按官方应用自带注释核实 | 空白与 Unicode 空白／方向符独立控制；控制字符可用名称或码点显示 |
| [Helix Editor configuration](https://docs.helix-editor.com/editor.html#editorwhitespace-section) | 官方文档 | editor.whitespace render、characters | 2026-12-07 | 已读／纳入 | 明确按类型拆分的显示选项 | 空格／Tab／NBSP／窄 NBSP／换行可独立控制 |
| sublimehq/Packages Default/Preferences.sublime-settings | 官方仓库候选路径 | raw GitHub Default/Preferences.sublime-settings | 2026-12-07 | 排除 | HTTP 404，改用官方应用随包文件 | 不用于推断内容 |

axtext 决策：保留既有默认隐藏普通空白，新增五种模式和类型开关；换行独立显示并可用 LF／CRLF／CR 名称区分实际分隔符。控制字符默认可见，采用名称或 U+ 码点标签；不替换 Emoji 的 ZWJ／ZWNJ 和变体选择符。显示转换在布局层完成，并建立双向列映射；复制、保存和撤销仍消费原 Buffer。颜色可覆盖主题，保留简化布局的有界行切片。
