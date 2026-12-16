#!/usr/bin/env python3
"""Generate categorized GitHub Release highlights from tagged commits."""

from __future__ import annotations

import argparse
import re
import subprocess
import sys
from pathlib import Path

from release_version import TAG, release_versions


CATEGORIES = {
    "Workspace and UI": r"workspaces?|windows?|panes?|tabs|tab (?:bar|reordering|navigation)|status bar|sidebar",
    "Syntax highlighting": r"syntax|grammars?|lexer|textmate",
    "Large files and recovery": (
        r"large files?|long lines?|wide rows?|memory|allocations?|drafts?|recovery|"
        r"packed rows|text rows|paged previews?"
    ),
    "Settings and themes": r"settings|preferences|themes?|fonts?|colors?|appearance",
    "Editing and search": r"edit(?:s|ing)?|search(?:es)?|find|replace|cut|indent(?:ation)?|selection|carets?|folds?|undo|ime",
    "Packaging and release": r"release|packag(?:e|es|ing)|bundles?|archives?|workflows?|license",
}
PATTERNS = {title: re.compile(rf"\b(?:{pattern})\b", re.IGNORECASE) for title, pattern in CATEGORIES.items()}
MAINTENANCE = re.compile(
    r"^(?:release axtext |document\b|docs?[:(]|tests?[:(])|\bin the [\w -]+ tests?$",
    re.IGNORECASE,
)
MARKDOWN = re.compile(r"([\\@*_~<>\[\]|`])")
MAX_PER_CATEGORY = 8


def git(*args: str) -> str:
    result = subprocess.run(["git", *args], check=True, capture_output=True, encoding="utf-8")
    return result.stdout.rstrip("\n")


def generate_highlights(tag: str, repository_url: str, published_tags: list[str]) -> tuple[str, str]:
    release_versions(tag)
    current_ref = f"refs/tags/{tag}"
    predecessors = set(
        git(
            "for-each-ref",
            f"--merged={current_ref}",
            f"--no-contains={current_ref}",
            "--format=%(refname:lstrip=2)",
            "refs/tags",
        ).splitlines()
    )
    previous_tag = next(
        (candidate for candidate in published_tags if TAG.fullmatch(candidate) and candidate in predecessors),
        "",
    )
    if previous_tag:
        revisions = f"refs/tags/{previous_tag}..{current_ref}"
        changelog = f"{repository_url}/compare/{previous_tag}...{tag}"
    else:
        revisions = current_ref
        changelog = f"{repository_url}/commits/{tag}"

    sections: dict[str, list[str]] = {title: [] for title in (*PATTERNS, "Other changes")}
    for row in git("log", "--no-merges", "--format=%h%x09%H%x09%s", revisions).split("\n"):
        if not row:
            continue
        short_sha, sha, subject = row.split("\t", 2)
        if not subject or MAINTENANCE.search(subject):
            continue
        subject_text = MARKDOWN.sub(r"\\\1", subject)
        entry = f"- {subject_text} ([#{short_sha}]({repository_url}/commit/{sha}))"
        title = next(
            (title for title, pattern in PATTERNS.items() if pattern.search(subject)),
            "Other changes",
        )
        if len(sections[title]) < MAX_PER_CATEGORY:
            sections[title].append(entry)

    lines = ["## Highlights", "", f"[Full changelog]({changelog})", ""]
    for title, entries in sections.items():
        if entries:
            lines.extend([f"### {title}", "", *entries, ""])
    return "\n".join(lines), previous_tag


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tag", required=True)
    parser.add_argument("--repository-url", required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()

    try:
        # The workflow supplies published tags newest first, one per line.
        body, previous_tag = generate_highlights(
            args.tag, args.repository_url.rstrip("/"), sys.stdin.read().splitlines()
        )
        args.output.write_text(body, encoding="utf-8")
    except subprocess.CalledProcessError as error:
        parser.error(error.stderr.strip())
    except (OSError, ValueError) as error:
        parser.error(str(error))
    print(previous_tag)


if __name__ == "__main__":
    main()
