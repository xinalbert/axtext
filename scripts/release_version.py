#!/usr/bin/env python3
"""Synchronize Cargo and macOS package versions from a dated release tag."""

from __future__ import annotations

import argparse
import plistlib
import re
from datetime import date
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
TAG = re.compile(r"([0-9]{4}-[0-9]{2}-[0-9]{2})(?:-([1-9][0-9]*))?")
CARGO = re.compile(r"([0-9]{4})\.([0-9]{1,2})\.([0-9]{1,2})(?:\+([1-9][0-9]*))?")
PACKAGE_VERSION = re.compile(
    r'(?m)(^\[package\]\n[^\[]*?^version\s*=\s*")([^"\n]+)(")'
)
LOCK_VERSION = re.compile(
    r'(?m)(^\[\[package\]\]\nname = "axtext"\nversion = ")([^"\n]+)(")'
)


def release_versions(tag: str) -> tuple[str, str, str]:
    """Return the Cargo, macOS display, and macOS build versions."""
    match = TAG.fullmatch(tag)
    if match is None:
        raise ValueError("expected a release tag in YYYY-MM-DD or YYYY-MM-DD-N format")
    release_date = date.fromisoformat(match[1])
    revision = match[2]
    display = f"{release_date.year}.{release_date.month}.{release_date.day}"
    build = match[1].replace("-", "")
    if revision is None:
        return display, display, build
    return f"{display}+{revision}", display, f"{build}.{revision}"


def tag_for_cargo(version: str) -> str:
    """Reconstruct the dated tag from the current Cargo manifest version."""
    match = CARGO.fullmatch(version)
    if match is None:
        raise ValueError(f"expected a dated Cargo package version, got {version!r}")
    release_date = date(int(match[1]), int(match[2]), int(match[3])).isoformat()
    return f"{release_date}-{match[4]}" if match[4] else release_date


def version_field(path: Path, pattern: re.Pattern[str]) -> tuple[str, re.Match[str]]:
    """Read the unique axtext version field without changing other packages."""
    text = path.read_text(encoding="utf-8")
    matches = list(pattern.finditer(text))
    if len(matches) != 1:
        raise ValueError(f"expected one axtext package version in {path}")
    return text, matches[0]


def synchronize(root: Path, tag: str | None, write: bool) -> str:
    """Check all version fields and optionally update them together."""
    manifest = root / "Cargo.toml"
    lockfile = root / "Cargo.lock"
    plist = root / "packaging/macos/Info.plist"
    manifest_text, manifest_match = version_field(manifest, PACKAGE_VERSION)
    lock_text, lock_match = version_field(lockfile, LOCK_VERSION)
    if tag is None:
        tag = tag_for_cargo(manifest_match[2])
    cargo, display, build = release_versions(tag)
    plist_bytes = plist.read_bytes()
    bundle = plistlib.loads(plist_bytes)
    bundle_versions = {
        "CFBundleShortVersionString": display,
        "CFBundleVersion": build,
    }

    changes = {}
    for path, text, match in (
        (manifest, manifest_text, manifest_match),
        (lockfile, lock_text, lock_match),
    ):
        if match[2] != cargo:
            start, end = match.span(2)
            changes[path] = (text[:start] + cargo + text[end:]).encode("utf-8")
    if any(bundle.get(key) != value for key, value in bundle_versions.items()):
        bundle.update(bundle_versions)
        changes[plist] = plistlib.dumps(bundle, sort_keys=False)

    if changes and not write:
        files = ", ".join(str(path.relative_to(root)) for path in changes)
        raise ValueError(f"metadata for {tag} differs in {files}")
    for path, content in changes.items():
        path.write_bytes(content)
    return tag


def main() -> None:
    """Run the release metadata check or update."""
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    sync = commands.add_parser("sync", help="update release metadata")
    sync.add_argument("--tag", required=True, help="release tag, YYYY-MM-DD[-N]")
    verify = commands.add_parser("verify", help="check release metadata")
    verify.add_argument("--tag", help="release tag, defaults to the Cargo version")
    args = parser.parse_args()
    try:
        tag = synchronize(ROOT, args.tag, write=args.command == "sync")
    except (OSError, ValueError, plistlib.InvalidFileException) as error:
        parser.error(str(error))
    print(f"axtext {tag}")


if __name__ == "__main__":
    main()
