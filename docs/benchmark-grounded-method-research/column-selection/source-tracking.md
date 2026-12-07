# 列选择交互来源

访问日期：2026-12-07。目标是原生 egui 的 Alt 拖动列选择。未找到可直接比较交互正确性的公开 benchmark；以下使用官方行为文档和源代码作为实现依据，不进行性能排名。

| source | source type | query/path | date/access date | status | included/excluded reason | evidence use |
| --- | --- | --- | --- | --- | --- | --- |
| [Sublime Text Column Selection](https://www.sublimetext.com/docs/column_selection.html) | 官方文档 | column_selection.html | 2026-12-07 | 已读／纳入 | 用户截图来自相同交互类型 | macOS Option+左键拖动；矩形由多个选区构成 |
| [VS Code Basic editing](https://code.visualstudio.com/docs/editing/codebasics#_column-box-selection) | 官方文档 | Column (box) selection、Multiple selections | 2026-12-07 | 已读／纳入 | 说明常见列选择与多光标的分工 | Alt 单击加光标，Shift+Alt 拖动列选择；多选区粘贴的按行分配 |
| [VS Code ColumnSelection](https://github.com/microsoft/vscode/blob/main/src/vs/editor/common/cursor/cursorColumnSelection.ts) | 官方源码，main 分支，访问时版本 | cursorColumnSelection.ts | 2026-12-07 | 已读／纳入 | 提供视觉列到每行真实位置转换的实现 | 保留视觉横坐标，逐行生成独立选区；短行处理有显式策略 |

axtext 决策：保留 Alt 单击，新增 Alt 拖动并兼容 Shift+Alt。使用 egui 的实际 galley 命中测试，而不是按字符数量模拟列宽；短行停在行尾，不补空格。软换行按屏幕行建立选区，折叠隐藏行不参与。文本、历史和多选区规范化仍由 Buffer 负责。中文／Emoji 字体回退效果需原生画面复核。
