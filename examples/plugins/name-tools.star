def _selected_name():
    value = selection()
    # The loader joins separate selected ranges with a newline.
    if not value or "\n" in value:
        fail("Select a name or phrase on one line")
    return value

def _words(value):
    words = []
    word = []
    chars = list(value.elems()) + [""]
    for index, char in enumerate(chars[:-1]):
        if not char.isalnum():
            if word:
                words.append("".join(word).lower())
                word = []
            continue
        if word and char.isupper():
            previous = word[-1]
            next_lower = chars[index + 1].islower()
            if previous.islower() or previous.isdigit() or (previous.isupper() and next_lower):
                words.append("".join(word).lower())
                word = []
        word.append(char)
    if word:
        words.append("".join(word).lower())
    if not words:
        fail("The selected name needs at least one letter or digit")
    return words

def _replace_name(value, formatted):
    if value != formatted:
        replace_selection(formatted)

def snake_case():
    """Title: Convert to snake_case
    Convert a selected name or phrase on one line to snake_case, such as HTTPServer to http_server.
    @locale zh-CN
    Title: 转为下划线命名
    将单行选区转为小写下划线命名，例如将 HTTPServer 转为 http_server。
    """
    value = _selected_name()
    _replace_name(value, "_".join(_words(value)))

def kebab_case():
    """Title: Convert to kebab-case
    Convert a selected name or phrase on one line to kebab-case, such as HTTPServer to http-server.
    @locale zh-CN
    Title: 转为连字符命名
    将单行选区转为小写连字符命名，例如将 HTTPServer 转为 http-server。
    """
    value = _selected_name()
    _replace_name(value, "-".join(_words(value)))

def camel_case():
    """Title: Convert to camelCase
    Convert a selected name or phrase on one line to lower camelCase, such as HTTP Server to httpServer.
    @locale zh-CN
    Title: 转为小驼峰命名
    将单行选区转为小驼峰命名，例如将 HTTP Server 转为 httpServer。
    """
    value = _selected_name()
    words = _words(value)
    _replace_name(value, words[0] + "".join([word.capitalize() for word in words[1:]]))
