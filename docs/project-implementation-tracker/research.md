# axtext 实施研究

## 缩略图代码块预览

- 时间：2026-12-07 10:35 +0800
- 检索问题：如何在原生 egui 编辑器的右侧缩略图中预览括号块、函数与类，并支持检索定位。
- 检索原因：用户要求检索后实施代码块预览；已有缩略图只显示行长，已有词法规则可以过滤字符串和注释。
- 来源列表：JetBrains [Editor basics](https://www.jetbrains.com/help/idea/using-code-editor.html) 的 scrollbar lens；VS Code [User interface](https://code.visualstudio.com/docs/editing/getting-started/userinterface) 的 Minimap 与 Outline；Tree-sitter [Introduction](https://tree-sitter.github.io/tree-sitter/) 的增量语法树和逐语言解析器说明。访问于 2026-12-07。
- 关键结论：悬停预览和可搜索结构列表是可参考的独立交互。TextMate 提供词法着色，不提供完整语法树。现有 Rust／Python／JavaScript／C 等词法状态可用于括号与缩进范围；本轮不引入每语言的 Tree-sitter 解析器。没有进行性能排名或声称词法索引具备完整语义分析能力。
- 对实施计划的影响：用户明确选择右侧函数／类目录，因此 BLOCKPREVIEW 默认显示可搜索目录，目录项悬停显示代码内容，支持括号块与定位，并保留切回缩略图。结构索引在后台生成，以标签的文档版本及语言校验结果。长块限制预览行数；大文件简化模式继续禁用右侧导航。
- 未解决问题：词法规则无法覆盖所有语言的嵌入式语法、宏和语义声明，未知语言可能没有目录项，可切回原有缩略图；不宣称完整语言解析支持。

## Alt 拖动列选择

- 时间：2026-12-07 12:50 +0800
- 检索问题：Sublime 风格 Alt／Option 拖动如何与多光标兼容，并保证不同文字和短行的列选择。
- 检索原因：用户要求先检索其他实现，再计划和实施；当前 Alt 单击加光标会直接返回，只有 Alt+Shift 拖动。
- 来源列表：[来源跟踪](../benchmark-grounded-method-research/column-selection/source-tracking.md)，包含 Sublime 官方列选择文档、VS Code 基础编辑文档和列选择源码，访问于 2026-12-07。
- 关键结论：Sublime 在 macOS 使用 Option+左键拖动；VS Code 默认 Shift+Alt 拖动，Alt 单击添加光标。两者使用多个独立选区，VS Code 实现按视觉列映射每行位置。采用官方行为与源码代理证据，没有公开 benchmark 排名。
- 对实施计划的影响：新增 COLUMNSELECT，Alt 单击与拖动按手势区分，兼容原键位；采用真实布局命中测试、短行钳制、屏幕行和折叠过滤，复用 Buffer 事务。增加数量反馈和 Escape 收回。
- 未解决问题：本轮不提供虚拟空格和常驻列选择模式；操作系统／窗口管理器可能占用 Alt+拖动，可继续使用 Alt+Shift。
- 实施与验收：COLUMNSELECT 已完成。新增 `ui::selection`、`paint::selection`，复用 Buffer 多选区事务；8 项交互专项、完整 151 项常规回归、构建与跨平台检查通过。macOS 实窗确认十行中文矩形、输入、撤销及状态栏。没有改变剪贴板按非空选区复制、每光标粘贴完整内容的既有行为，VS Code 按行分发粘贴留作独立选项。

## 隐藏字符显示设置

- 时间：2026-12-07 13:08 +0800
- 检索问题：常见编辑器如何区分空白显示范围、字符类型和控制字符，并保持编辑坐标。
- 检索原因：用户要求先参考其他项目，再检查 axtext 并实施隐藏字符设置。现有绘制只有普通空格／Tab 与绑定的美元换行标记，缺少 trailing 模式及独立设置。
- 来源列表：[来源跟踪](../benchmark-grounded-method-research/invisible-characters/source-tracking.md)，包括 VS Code 官方设置／行渲染源码、Sublime 官方文档与应用自带默认设置、Helix 官方配置说明，访问于 2026-12-07。
- 关键结论：范围模式与字符类型是两个独立维度；boundary 需要排除词间单个空格而非仅显示首尾；控制字符使用独立开关，必须维护原文与显示位置映射。无直接 benchmark，不做排名。
- 对实施计划的影响：新增 INVISIBLES，五种模式加类型／颜色设置；换行按真实分隔符独立显示；控制字符在布局层转换并复用命中映射。新增模式选择入口与普通显示开关。
- 未解决问题：不实现完整双向排版；ZWJ／ZWNJ 与变体选择符保持原样以保留文本字形。
- 实施与验收：INVISIBLES 已完成。新增五种空白模式、类型／颜色开关、独立真实换行和控制字符标签，排版与原字符共用坐标映射。7 项专项、158 项常规回归、构建及跨平台检查通过；macOS 原生暗亮截图完成检查。配置文件加载机制保持保存后重启，菜单与命令面板操作即时生效并保存用户覆盖值。

## 图形设置

- 时间：2026-12-08 11:03 +0800
- 检索问题：如何把 JSON 设置规则映射到图形控件，并保留可编辑的 JSONC 文档。
- 检索原因：用户希望设置页采用类似 VS Code 的图形规则。
- 来源列表：[VS Code 设置编辑器](https://code.visualstudio.com/docs/configure/settings) · [VS Code 配置贡献点](https://code.visualstudio.com/api/references/contribution-points#contributes.configuration) · [jsonc-parser CST API](https://docs.rs/jsonc-parser/latest/jsonc_parser/cst/index.html)
- 关键结论：配置的类型和枚举可驱动表单，可搜索分组对应已有偏好。CST 可以在更改单项时保留 JSONC 中其余键和注释。
- 对实施计划的影响：通过独立规则声明分组、标签和枚举，默认类型取自现有配置。复用同一编辑草稿和保存流程，验证单项修改后保留其他字段和注释。
- 未解决问题：兼容键和未登记的扩展字段继续通过 JSON 编辑。
