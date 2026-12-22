def _input():
    return selection() or text()

def word_count():
    """Count whitespace-separated words and nonblank lines in the selection or document."""
    content = _input()
    nonblank = 0
    for line in content.split("\n"):
        if line.strip():
            nonblank += 1
    print("Words: {} | Nonblank lines: {}".format(len(content.split()), nonblank))

def word_freq():
    """Show the ten most frequent whitespace-separated words, ignoring case and keeping punctuation."""
    counts = {}
    for word in _input().lower().split():
        counts[word] = counts.get(word, 0) + 1
    if not counts:
        print("No words")
        return
    for negative_count, word in sorted([(-count, word) for word, count in counts.items()])[:10]:
        print("{}\t{}".format(-negative_count, word))
