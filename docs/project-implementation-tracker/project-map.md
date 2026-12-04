# axtext 项目地图

## 项目概览

- 用途：基于 Rust、eframe 和 egui 的多标签桌面文本编辑器。
- 主要入口：[src/main.rs](../../src/main.rs) 解析命令行并启动窗口，[README.md](../../README.md) 记录构建方式和快捷键。

## 索引范围

- 根目录：`<repo-root>`
- 覆盖：Cargo 清单、编辑与文件操作、绘制与交互、会话、内联测试及编辑器能力基线和实施验收。
- 排除：构建产物、桌面采集物、本机偏好和临时探针。

## 目录地图

| Path | Purpose | Open When | Notes |
| --- | --- | --- | --- |
| `<repo-root>` | Cargo 工程和使用文档 | 构建、查默认值和仓库规则 | `Cargo.toml` 固定 [axeguiponent](https://github.com/xinalbert/axeguiponent) 的 GitHub 提交 |
| `src/` | 应用源码与内联测试 | 查功能入口、数据流和回归点 | 每个标签持有 `Buffer` 与独立排版缓存 |
| `grammars/` | 运行时 TextMate 语法与 VS Code 语言注册数据 | 添加语言或准备独立安装 | [语法文件使用说明](../../grammars/README.md) |
| `locales/` | axtext 应用界面文案 | 添加或维护译文 | 英文为回退语言 |
| `docs/project-implementation-tracker/` | 功能盘点和实施计划 | 查看里程碑与验收条件 | [当前计划](current.md) · [功能基线](notes/editor-capabilities/audit.md) |

## 关键文件

| Path | Role | Key Symbols / Sections | Read For |
| --- | --- | --- | --- |
| `src/main.rs` | 启动和 CLI | `main` | 参数、会话恢复、窗口和截图入口 |
| `src/ui.rs` | 单个编辑窗口的状态、事件与焦点 | `App`、`process_input`、`on_key` | IME、键盘映射和编辑回归 |
| `src/ui/workspace.rs`、`src/ui/workspace/persistence.rs` | Workspace 窗口协调及状态恢复 | `Workspace`、`move_tab`、`progress_quit`、`commit` | 原生窗口关闭、拆窗、快照与草稿提交 |
| `src/cmd.rs`、`src/commands.rs` | 命令与派发 | `Cmd`、`Intent`、`App::run`、`replace_current` | 编辑、查找和命令面板 |
| `src/ui/directories.rs` | 快速打开与侧栏目录枚举 | `file_items`、`refresh_side`、`refresh_changed_directories` | 排序与过滤、目录变化检测、符号链接 |
| `src/ui/files.rs` | 已打开文档的文件操作 | `Files`、`FileDialog`、`finish_loads`、`commit_saved_tab` | 保存与重载提交、关闭确认、批量加载标签及后台结果校验 |
| `src/buffer.rs` | 文本、选择和共享历史 | `Buffer`、`Pt`、`Snapshot`、`commit_save` | 编码与换行现状、重复短行共享、编辑事务、缓冲区内联测试 |
| `src/view.rs`、`src/paint.rs` | 窗口布局及文本排版 | `status_bar`、`editor`、`paint_text`、`Doc::sync` | 滚动、折行、命中测试、缩略图和状态栏 |
| `src/accessibility.rs` | 编辑器正文的无障碍表示 | `DocumentText::update`、`DocumentText::selection` | AccessKit 文本、屏幕坐标、选区和文档版本校验 |
| `src/grammars.rs`、`src/grammars/highlight.rs` | 语法文件注册、识别与增量高亮 | `Catalog`、`Highlight` | 文件关联、引用和注入、跨行状态、主题配色 |
| `src/i18n.rs` | 界面语言解析、Fluent 格式化和英语回退 | `Language`、`Locale` | 系统语言、菜单共享 ID、动态提示 |
| `src/syntax.rs` | 编辑命令的语言模式和词法检查 | `Lang::from_path`、`tokenize` | 折叠、括号、注释及代码编辑上下文 |
| `src/file_io.rs`、`src/loading.rs`、`src/editorconfig.rs` | 文件持久化、后台打开和配置规则 | 编解码、磁盘版本、原子提交、后台加载队列与并发限制 | 文件格式、覆盖防护与分页预览 |
| `src/search.rs`、`src/code.rs` | 搜索和代码结构 | 查询键、匹配结果生命周期、词法检查点、括号和折叠 | 替换与语言级交互 |
| `src/prefs.rs`、`src/session.rs` | 偏好和会话数据 | `Settings`、`SavedWorkspace`、`WorkspaceStore` | 配置加载、版本迁移、快照文件和恢复草稿 |
| `AGENTS.md`、`MECHANICS.md`、`mechanics.json` | 开发约定和编辑器机制 | 构建命令、指标、快捷键说明 | 默认行为变化时用于同步文档 |

## 常用定位

- 输入从 `ui::App` 进入，通过 `Cmd` 或 `Intent` 到 `commands.rs`，再修改 `Buffer`。
- 文件命令和确认对话框通过 `ui::files` 提交。后台重载、查找和 AccessKit 使用 `Tab::document_version` 检查文档版本。
- 展示从 `view::editor` 进入 `paint::Doc`，文档 `revision` 参与布局缓存失效。
- 全量检查从仓库根目录运行 `cargo build --locked` 和 `cargo test --locked`，热缓存可加 `--offline`。

## 忽略与未索引

- `target/`、`data/Preferences.json`、`shots/`、Craft 会话和临时测试夹具。

## 刷新规则

- 刷新触发：入口、文件职责、运行路径或项目范围发生变化。
- 最近依据：2026-12-04 工作树的 `Cargo.toml`、`README.md`、`src/`、`grammars/`、`locales/` 和仓库规则。

## 最后更新时间

- 2026-12-04 17:35 +0800
