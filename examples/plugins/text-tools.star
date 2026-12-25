def _integer_option(default, error):
    options = args()
    if len(options) > 1 or (options and options[0].strip("0123456789")):
        fail(error)
    return int(options[0]) if options else default

def todo_list():
    """Title: List TODO and FIXME Lines
    List lines containing TODO: or FIXME: with their document line numbers. Count is 1 to 100 and defaults to 20.
    @locale zh-CN
    Title: 列出待办和待修复项
    列出含有 TODO: 或 FIXME: 的行及其行号。默认显示 20 条，可指定 1 到 100 条。
    Usage: [count]
    Example: 5
    Example: 50
    """
    error = "Expected a count from 1 to 100"
    limit = _integer_option(20, error)
    if limit < 1 or limit > 100:
        fail(error)
    matches = 0
    for index, line in enumerate(text().split("\n")):
        todo = line.find("TODO:")
        fixme = line.find("FIXME:")
        if todo == -1 or (fixme != -1 and fixme < todo):
            todo = fixme
        if todo == -1:
            continue
        matches += 1
        if matches <= limit:
            annotation = line[todo:]
            preview = annotation[:120] + ("…" if len(annotation) > 120 else "")
            print("{}\t{}".format(index + 1, preview))
    if not matches:
        print("No TODO: or FIXME: lines.")
    elif matches > limit:
        print("Showing {} of {} matching lines".format(limit, matches))

def number_lines():
    """Title: Number Lines
    Prefix each document line with a number and a tab, including blank lines. Start at 1 by default.
    @locale zh-CN
    Title: 为每行添加行号
    在每行开头加上序号和制表符，包括空行。默认从 1 开始，可指定起始序号。
    Usage: [start]
    Example: 0
    Example: 100
    """
    start = _integer_option(1, "Expected a non-negative starting number")
    content = text()
    if not content:
        return
    lines = content.split("\n")
    if content.endswith("\n"):
        lines.pop()
    numbered = ["{}\t{}".format(start + index, line) for index, line in enumerate(lines)]
    replace_text("\n".join(numbered) + ("\n" if content.endswith("\n") else ""))

def join_comma():
    """Title: Join Lines with Commas
    Trim nonblank lines in the document and join them with commas on one line.
    @locale zh-CN
    Title: 用逗号合并行
    去掉非空行首尾的空白，再用逗号把它们合并为一行。
    """
    content = text()
    items = [line.strip() for line in content.split("\n") if line.strip()]
    if items:
        replace_text(", ".join(items) + ("\n" if content.endswith("\n") else ""))
