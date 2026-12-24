_DIGITS = "0123456789"

def _document_lines():
    content = text()
    if content.endswith("\n"):
        return content[:-1].split("\n"), "\n"
    return content.split("\n"), ""

def reverse_lines():
    """Reverse the order of all lines in the document, including blank lines."""
    lines, ending = _document_lines()
    replace_text("\n".join(lines[::-1]) + ending)

def uniq_adjacent():
    """Collapse consecutive matching lines, keeping the first line in each group. Matching is case-sensitive by default.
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
    """Sort all lines by text and number. By default file2 comes before file10.
    Usage: [asc|desc]
    Example: asc
    Example: desc
    """
    options = args()
    if options and options not in (["asc"], ["desc"]):
        fail("Expected asc or desc")
    lines, ending = _document_lines()
    replace_text("\n".join(sorted(lines, key = _natural_key, reverse = options == ["desc"])) + ending)
