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
    """Show the most frequent whitespace-separated words, ignoring case and keeping punctuation. Count is 1 to 100 and defaults to 10.
    Usage: [count]
    Example: 5
    Example: 20
    """
    options = args()
    if len(options) > 1 or (options and options[0].strip("0123456789")):
        fail("Expected a count from 1 to 100")
    limit = int(options[0]) if options else 10
    if limit < 1 or limit > 100:
        fail("Expected a count from 1 to 100")
    counts = {}
    for word in _input().lower().split():
        counts[word] = counts.get(word, 0) + 1
    if not counts:
        print("No words")
        return
    for negative_count, word in sorted([(-count, word) for word, count in counts.items()])[:limit]:
        preview = word[:120] + ("…" if len(word) > 120 else "")
        print("{}\t{}".format(-negative_count, preview))
