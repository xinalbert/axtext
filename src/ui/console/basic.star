def clean():
    run("trim-lines")
    run("remove-blank-lines")

def deduplicate():
    run("trim-lines")
    run("unique-lines")

def sort_unique():
    run("trim-lines")
    run("remove-blank-lines")
    run("unique-lines")
    run("sort-lines")

def rtrim():
    replace_text("\n".join([line.rstrip() for line in text().split("\n")]))

def squeeze():
    lines = text().split("\n")
    final_newline = len(lines) > 1 and lines[-1] == ""
    if final_newline:
        lines.pop()
    kept = []
    previous_blank = False
    for line in lines:
        blank = not line.strip()
        if not (blank and previous_blank):
            kept.append(line)
        previous_blank = blank
    if final_newline:
        kept.append("")
    replace_text("\n".join(kept))

def line_freq():
    counts = {}
    for line in (selection() or text()).split("\n"):
        if line.strip():
            counts[line] = counts.get(line, 0) + 1
    repeated = sorted([(-count, line) for line, count in counts.items() if count > 1])
    if not repeated:
        print("No repeated nonblank lines.")
    for negative_count, line in repeated[:10]:
        preview = line[:120].replace("\\", "\\\\").replace('"', '\\"').replace("\t", "\\t")
        suffix = "…" if len(line) > 120 else ""
        print('{}\t"{}"{}'.format(-negative_count, preview, suffix))
