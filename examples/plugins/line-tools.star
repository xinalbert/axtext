_DIGITS = "0123456789"

def _document_lines():
    content = text()
    if content.endswith("\n"):
        return content[:-1].split("\n"), "\n"
    return content.split("\n"), ""

def reverse_lines():
    """Title: Reverse Lines
    Reverse the order of all lines in the document, including blank lines.
    @locale zh-CN
    Title: 反转行顺序
    反转全文的行顺序，包括空行。
    """
    lines, ending = _document_lines()
    replace_text("\n".join(lines[::-1]) + ending)

def uniq_adjacent():
    """Title: Remove Consecutive Duplicate Lines
    Collapse consecutive matching lines, keeping the first line in each group. Matching is case-sensitive by default.
    @locale zh-CN
    Title: 去除相邻重复行
    每组连续重复行保留第一行。默认区分大小写，可用 ignore-case 忽略大小写。
    Usage: [ignore-case]
    Example: ignore-case
    """
    options = args()
    if options and options != ["ignore-case"]:
        fail("Expected ignore-case")
    ignore_case = bool(options)
    lines, ending = _document_lines()
    kept = []
    previous = None
    for line in lines:
        key = line.lower() if ignore_case else line
        if key != previous:
            kept.append(line)
        previous = key
    replace_text("\n".join(kept) + ending)

def _sort_part(chars, numeric):
    value = "".join(chars)
    if numeric:
        digits = value.lstrip("0")
        return (1, len(digits), digits)
    return (0, value)

def _natural_key(line):
    parts = []
    chars = []
    numeric = False
    for char in line.elems():
        is_digit = char in _DIGITS
        if chars and numeric != is_digit:
            parts.append(_sort_part(chars, numeric))
            chars = []
        numeric = is_digit
        chars.append(char)
    if chars:
        parts.append(_sort_part(chars, numeric))
    return parts

def sort_natural():
    """Title: Natural Line Sort
    Sort all lines by text and number. By default file2 comes before file10.
    @locale zh-CN
    Title: 按自然顺序排序
    按文本和数字值排列全文。默认升序，例如 file2 排在 file10 前面。
    Usage: [asc|desc]
    Example: asc
    Example: desc
    """
    options = args()
    if options and options not in (["asc"], ["desc"]):
        fail("Expected asc or desc")
    lines, ending = _document_lines()
    replace_text("\n".join(sorted(lines, key = _natural_key, reverse = options == ["desc"])) + ending)
