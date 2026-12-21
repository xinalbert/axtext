# axtext 项目地图

## 项目概览

- 用途：基于 Rust、eframe 和 egui 的多标签桌面文本编辑器。
- 主要入口：[src/main.rs](../../src/main.rs) 解析命令行并启动窗口，[开发指南](../development.md) 记录构建方式，[快捷键](../shortcuts.md) 列出平台键位。

## 索引范围

- 根目录：`<repo-root>`
- 覆盖：Cargo 清单、编辑与文件操作、绘制与交互、会话、macOS 应用打包、内联测试、编辑器能力基线和实施验收。
- 排除：构建产物、桌面采集物、本机偏好和临时探针。

## 目录地图

| Path | Purpose | Open When | Notes |
| --- | --- | --- | --- |
| `<repo-root>` | Cargo 工程和使用文档 | 构建、查默认值和仓库规则 | `Cargo.toml` 和 `Cargo.lock` 记录依赖 |
| `src/` | 应用源码与内联测试 | 查功能入口、数据流和回归点 | 每个标签持有 `Buffer` 与独立排版缓存 |
| `src/view/widgets/` | 内置标签栏、命令面板和状态栏控件 | 查控件绘制、焦点和动作回归 | 窗口层接收动作并负责派发 |
| `grammars/` | 运行时 TextMate 语法与 VS Code 语言注册数据 | 添加语言或准备独立安装 | [语法文件使用说明](../../grammars/README.md) |
| `locales/` | axtext 应用界面文案 | 添加或维护译文 | 英文为回退语言 |
| `packaging/macos/` | 本地 macOS 应用包 | 打包、签名或登记可打开的文件类型 | [打包与版本说明](../../packaging/macos/README.md) |
| `docs/project-implementation-tracker/` | 功能盘点和实施计划 | 查看里程碑与验收条件 | [当前计划](current.md) · [功能基线](notes/editor-capabilities/audit.md) |

## 关键文件

| Path | Role | Key Symbols / Sections | Read For |
| --- | --- | --- | --- |
| `src/main.rs` | 启动和 CLI | `main` | 参数、会话恢复、窗口和截图入口 |
| `src/macos_open.rs` | AppKit 文档打开事件 | `run`、`open_urls` | 将 Launch Services 发来的路径排队，由 Workspace 交给当前编辑窗口 |
| `scripts/release_version.py` | 发行版本同步和校验 | `sync`、`verify` | 按日期标签同步 Cargo 清单、锁文件和 macOS 版本字段 |
| `src/ui.rs`、`src/ui/input.rs`、`src/ui/keys.rs` | 单窗口状态、事件顺序和键位 | `App`、`process_input`、`on_key` | 焦点、IME、快捷键和空窗口输入 |
| `src/ui/tab.rs` | 标签身份、文档版本、缓存与恢复 | `Tab`、`document_version`、`replace_buffer`、`retarget` | 文件替换和改名的状态变更，草稿和布局缓存 |
| `src/ui/workspace.rs`、`src/ui/workspace/persistence.rs` | Workspace 窗口协调及状态恢复 | `Workspace`、`move_tab`、`progress_quit`、`commit` | 原生窗口关闭、拆窗、快照与草稿提交 |
| `src/cmd.rs`、`src/commands.rs` | 命令类型与派发 | `Cmd`、`Intent`、`App::run` | 编辑命令和窗口级动作 |
| `src/commands/find.rs`、`src/commands/navigation.rs`、`src/commands/prompts.rs` | 正文查找、文档导航及命令入口 | `replace_current`、`move_caret_by`、`open_overlay` | 查找版本校验、光标与滚动、命令面板及提示框 |
| `src/ui/directories.rs` | 快速打开与侧栏目录枚举 | `file_items`、`refresh_side`、`refresh_changed_directories` | 排序与过滤、目录变化检测、符号链接 |
| `src/ui/file_actions.rs`、`src/view/sidebar.rs` | 文件菜单目标、文件操作与侧栏展示 | `FileAction`、`Target`、`Mutation`、`run_file_action` | 编辑菜单和右键菜单共用命令，重命名与废纸篓操作、跨窗口同步 |
| `src/git.rs`、`src/git/tests.rs`、`src/git/diff.rs` | 系统 Git 后台接口、差异解析与真实仓库回归 | `Git`、`Snapshot`、`Action`、`parse_status`、`diff::Document` | 仓库发现、差异行号与增删对齐、暂存、提交、分支、远程、输出限额与写操作串行 |
| `src/git/refresh.rs`、`src/ui/source_control/decorations.rs` | Git 局部刷新与文件树状态索引 | `Invalidation`、`Watch`、`Git::refresh`、`Cache`、`Decoration` | 原生事件按路径失效、索引／refs／config 更新、暂存区版本保护、多仓库文件和父目录状态汇总 |
| `src/ui/source_control.rs`、`src/view/git.rs`、`src/view/git/diff.rs` | 窗口所属 Git 状态与原生界面 | `State`、`Request`、`App::git_request`、`activate_git_diff`、`sidebar`、`editor` | 后台结果归属、仓库切换、提交草稿、紧凑改动列表、只读差异标签及跨窗口未保存校验 |
| `src/view/activity.rs`、`src/view/icons.rs` | 原生活动栏与共享线条图标 | `activity::show`、`Icon::button` | 文件／Git 切换与收起、改动角标、查找与设置入口；保留底部状态栏完整宽度 |
| `src/ui/files.rs` | 已打开文档的文件操作 | `Files`、`FileDialog`、`close_all_tabs`、`finish_tab_removal`、`finish_loads`、`commit_saved_tab` | 保存与重载提交、关闭确认、空窗口与批量关闭、加载标签及后台结果校验 |
| `src/buffer.rs` | 文本、选择和共享历史 | `Buffer`、`Pt`、`Snapshot`、`commit_save` | 编码与换行现状、重复短行共享、编辑事务、缓冲区回归测试 |
| `src/ui/selection.rs`、`src/paint/selection.rs` | 鼠标手势与列选择几何 | `on_pointer_button`、`update_drag`、`scroll_column_drag`、`Doc::column_regions` | Alt 单击／拖动分流、屏幕行命中、字素边界、短行、折叠过滤、边缘滚动；复用 Buffer 多选区与编辑事务 |
| `src/buffer/typing.rs` | 按语言和上下文辅助输入 | `Options`、`Buffer::type_text`、`empty_pair`、`insert_newline` | 配对／跳过、选区包裹、成对退格、缩进与结构编辑撤销边界；沿用 Buffer 的文本替换和多选区事务 |
| `src/prefs/invisibles.rs`、`src/paint/invisibles.rs`、`src/view/editor/invisibles.rs` | 隐藏字符设置、显示转换及空白叠加 | `WhitespaceMode`、`Controls`、`columns`、`markers`、`show` | 五种范围、字符类型和颜色、控制标签双向坐标映射、原文保真、真实换行及可见行标记 |
| `src/view.rs`、`src/view/` | 窗口布局和面板绘制 | `view::paint`、`tabs.rs`、`status.rs`、`panels.rs` | 面板绘制顺序、标签栏、底栏与查找、命令面板及文件对话框 |
| `src/view/editor.rs`、`src/paint.rs` | 编辑区绘制及文本排版 | `editor`、`paint_text`、`Doc::sync` | 滚动、折行、命中测试和右侧导航 |
| `src/ui/fonts.rs`、`src/ui/screenshot.rs` | 字体注册和原生窗口截图 | `install_fonts`、`Shot` | 系统等宽字体、截图模式与 PNG 写出 |
| `src/view/tab_drag.rs`、`src/ui/macos_window.rs` | 标签排序与 macOS 原生拖动隔离 | `tab_drag::show`、`configure`、`App::reorder_tab` | 从固定组件的稳定响应读取拖动位置，栏内排序、栏外拆窗，空白区显式拖窗 |
| `src/code/blocks.rs`、`src/view/outline.rs` | 后台代码范围索引和右侧目录 | `Cache::update`、`Cache::matching`、`outline::show` | 函数／类及括号块、词法保护、文档版本失效、查询缓存、可见条目绘制、悬停预览和自动跟随 |
| `src/accessibility.rs` | 编辑器正文的无障碍表示 | `DocumentText::update`、`DocumentText::selection` | AccessKit 文本、屏幕坐标、选区和文档版本校验 |
| `src/grammars.rs`、`src/grammars/highlight.rs` | 语法文件注册、识别与增量高亮 | `Catalog`、`Highlight` | 文件关联、引用和注入、跨行状态、主题配色 |
| `src/i18n.rs` | 界面语言解析、Fluent 格式化和英语回退 | `Language`、`Locale` | 系统语言、菜单共享 ID、动态提示 |
| `src/syntax.rs` | 编辑命令的语言模式和词法检查 | `Lang::from_path`、`Lang::from_scope`、`tokenize` | 折叠、括号、注释及代码编辑上下文，手动语法选择与输入辅助共用语言模式 |
| `src/buffer/persistence.rs`、`src/file_io.rs`、`src/loading.rs`、`src/editorconfig.rs` | 文件持久化、后台打开和配置规则 | 编解码、磁盘版本、原子提交、后台加载队列与并发限制 | 文件格式、覆盖防护与分页预览 |
| `src/search.rs`、`src/code.rs` | 搜索和代码结构 | 查询键、匹配结果生命周期、词法检查点、括号和折叠 | 替换与语言级交互 |
| `src/project_search.rs`、`src/ui/project_search.rs`、`src/view/project_search.rs` | 项目全文搜索 | `Search::start`、`scan`、`open_project_hit`、`show` | 忽略规则、目录和文件筛选、已加载缓冲区快照、异步定位和侧栏结果 |
| `src/prefs.rs`、`src/session.rs` | 偏好和会话数据 | `Settings`、`SavedWorkspace`、`WorkspaceStore`、`Recovery` | 配置加载、版本迁移、快照文件、恢复草稿及显式释放会话锁 |
| `data/Preferences.ui.json`、`src/prefs/form.rs`、`src/view/settings.rs`、`src/ui/settings_page.rs` | 图形设置与 JSON 草稿 | `Rule`、`Edit`、`State::show`、`SettingsPage` | 分类、搜索、控件推导、单项 JSONC 编辑和共用的保存路径 |
| `AGENTS.md`、`MECHANICS.md`、`mechanics.json` | 开发约定和编辑器机制 | 构建命令、指标、快捷键说明 | 默认行为变化时用于同步文档 |

## 常用定位

- 输入从 `ui::App` 进入，由 `ui/input.rs` 按顺序处理，再通过 `Cmd` 或 `Intent` 进入 `commands.rs`。正文改动交给 `Buffer`。
- 键入、退格和换行在 `buffer::typing` 决策，通过 `code::cursor_context`、`closing_quote` 和行 token 识别注释／字符串。`Tab::sync_editing_language` 在编辑派发时同步手动语言；粘贴和 IME 提交使用原有字面插入路径。
- 文件命令和确认对话框通过 `ui::files` 提交。后台重载、查找和 AccessKit 使用 `Tab::document_version` 检查文档版本。
- 项目搜索从活动栏或 `Cmd::FindInFiles` 进入。目录遍历和匹配在后台运行。结果定位核对缓冲区版本或磁盘版本与解码编码，后台打开完成后再选中命中。
- Git 从侧栏或 `Cmd::ShowGit` 进入，通过 `ui::source_control` 发起后台请求，由 `git::Git` 调系统可执行文件。切分支和 Pull 经 Workspace 检查全部窗口的未保存文档。
- Git 差异在后台解析成行范围；视图消费共享结果，顶部保留临时差异标签。活动差异不接收正文输入，普通文档、撤销和分屏状态保持在原窗口中；临时差异不写入 Workspace 快照。
- Git 文件树状态从每个根目录后台发现仓库，原生通知只标记失效路径，`Git::refresh` 查询真实状态。结果按仓库合并；只有变化的文件／祖先及受影响比较被更新。手动刷新完整检查，原生监听失败时保留定时后备。
- 鼠标手势由 `ui::selection` 识别；矩形按 `paint::Doc` 的实际 galley 坐标生成多选区，通过 `Intent::SelectRegions` 交给 Buffer 规范化。屏外行按需排版，短行不补空格；显式选择操作切断此前输入的撤销合并。
- 隐藏字符配置由 `prefs::invisibles` 验证。`Doc::configure_invisibles` 将控制字符策略纳入布局缓存键；渲染标签与列映射使用同一规则。普通空白和真实换行由 `view::editor::invisibles` 根据原字符、选区和混合分隔符叠加绘制，Buffer 内容及读屏原文不替换。
- 展示从 `view/editor.rs` 进入 `paint::Doc`，文档 `revision` 参与布局缓存失效。
- 全量检查从仓库根目录运行 `cargo build --locked` 和 `cargo test --locked`，热缓存可加 `--offline`。

## 忽略与未索引

- `target/`、`dist/`、`data/Preferences.json`、`shots/`、Craft 会话和临时测试夹具。

## 刷新规则

- 刷新触发：入口、文件职责、运行路径或项目范围发生变化。
- 最近依据：2026-12-10 工作树的 `Cargo.toml`、`README.md`、`src/`、`packaging/macos/`、`scripts/release_version.py` 和仓库规则。

## 最后更新时间

- 2026-12-10 15:26 +0800
