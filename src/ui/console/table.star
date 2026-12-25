def tsv_check():
    clear_diagnostic_marks()
    chinese = locale() == "zh-CN"
    expected = 0
    rows = 0
    mismatches = 0
    for index, line in enumerate(text().split("\n")):
        if not line:
            continue
        rows += 1
        columns = line.count("\t") + 1
        if not expected:
            expected = columns
        if columns != expected:
            mismatches += 1
            if mismatches <= 20:
                message = "应有 {} 列，实际有 {} 列。" if chinese else "Expected {} columns, found {}."
                diagnostic("error", message.format(expected, columns), index + 1)
    if rows:
        summary = "行数：{} | 预期列数：{} | 列数不符：{}" if chinese else "Rows: {} | Expected columns: {} | Mismatched rows: {}"
        print(summary.format(rows, expected, mismatches))
    else:
        print("没有 TSV 数据行。" if chinese else "No TSV rows.")

def _rows(content):
    body = content[:-1] if content.endswith("\n") else content
    if not body:
        fail("No TSV rows")
    rows = [line.split("\t") for line in body.split("\n")]
    width = len(rows[0])
    for index, row in enumerate(rows):
        if len(row) != width:
            fail("Line {}: expected {} columns, found {}".format(index + 1, width, len(row)))
    return rows

def _column(value, width):
    if value.strip("0123456789"):
        fail("Expected a column number: " + value)
    number = int(value)
    if number < 1 or number > width:
        fail("Column {} is outside 1–{}".format(number, width))
    return number - 1

def _join_lines(lines, original):
    return "\n".join(lines) + ("\n" if original.endswith("\n") else "")

def tsv_cut():
    """Keep or reorder the specified TSV columns.
    Usage: <column> [column ...]
    Example: 2
    Example: 1 3
    Example: 3 1
    """
    options = args()
    if not options:
        fail("Expected one or more column numbers")
    content = text()
    rows = _rows(content)
    columns = [_column(value, len(rows[0])) for value in options]
    replace_text(_join_lines(["\t".join([row[column] for column in columns]) for row in rows], content))

def _column_and_start(options, width):
    if not options or len(options) > 2 or (len(options) == 2 and options[1] != "--no-header"):
        fail("Expected a column number and optional --no-header")
    return _column(options[0], width), 0 if len(options) == 2 else 1

def _sort_key(entry):
    return entry[0]

def tsv_sort():
    """Sort TSV rows by a column, preserving the header by default.
    Usage: <column> [--no-header]
    Example: 3
    Example: 2 --no-header
    """
    content = text()
    rows = _rows(content)
    column, start = _column_and_start(args(), len(rows[0]))
    data = rows[start:]
    values = [row[column].strip() for row in data]
    numbers = [parse_number(value) for value in values]
    numeric = all([not value or number != None for value, number in zip(values, numbers)])
    keys = numbers if numeric else [row[column] for row in data]
    entries = [((not value, key if value else 0), row) for value, key, row in zip(values, keys, data)]
    ordered = rows[:start] + [row for _, row in sorted(entries, key = _sort_key)]
    replace_text(_join_lines(["\t".join(row) for row in ordered], content))

def tsv_freq():
    """Report the ten most frequent values in a TSV column.
    Usage: <column> [--no-header]
    Example: 2
    Example: 1 --no-header
    """
    rows = _rows(text())
    column, start = _column_and_start(args(), len(rows[0]))
    counts = {}
    for row in rows[start:]:
        value = row[column]
        counts[value] = counts.get(value, 0) + 1
    if not counts:
        print("No TSV data rows.")
        return
    print("Count\tValue")
    ordered = sorted([(-count, value) for value, count in counts.items()])
    for negative_count, value in ordered[:10]:
        preview = value[:120].replace("\\", "\\\\").replace('"', '\\"')
        suffix = "…" if len(value) > 120 else ""
        print('{}\t"{}"{}'.format(-negative_count, preview, suffix))
    if len(ordered) > 10:
        print("Showing 10 of {} distinct values".format(len(ordered)))

def _markdown_row(fields):
    escaped = [field.replace("\\", "\\\\").replace("|", "\\|") for field in fields]
    return "| " + " | ".join(escaped) + " |"

def md_table():
    """Convert the selected TSV table or the whole document to Markdown."""
    selected = selection(single = True)
    content = selected or text()
    rows = _rows(content)
    lines = [_markdown_row(rows[0]), _markdown_row(["---"] * len(rows[0]))]
    lines.extend([_markdown_row(row) for row in rows[1:]])
    result = _join_lines(lines, content)
    if selected:
        replace_selection(result)
    else:
        replace_text(result)
