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
    """Convert a selected name or phrase on one line to snake_case, such as HTTPServer to http_server."""
    value = _selected_name()
    _replace_name(value, "_".join(_words(value)))

def kebab_case():
    """Convert a selected name or phrase on one line to kebab-case, such as HTTPServer to http-server."""
    value = _selected_name()
    _replace_name(value, "-".join(_words(value)))

def camel_case():
    """Convert a selected name or phrase on one line to lower camelCase, such as HTTP Server to httpServer."""
    value = _selected_name()
    words = _words(value)
    _replace_name(value, words[0] + "".join([word.capitalize() for word in words[1:]]))
