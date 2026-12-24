# macOS packaging and versions

From the repository root, build a locally signed `.app` with Rust and Python 3.

```sh
sh packaging/macos/build-app.sh
```

The default output is `dist/axtext.app`. Pass another `.app` path to change the
destination. For a prebuilt macOS executable from the same package version, set
`AXTEXT_BINARY_PATH` to its path. Run `sh packaging/macos/sign-app.sh dist/axtext.app`
to sign and verify the bundle after changing its contents.

## Finder integration

Move the app to Applications and choose
**Open With → axtext** in Finder. To set the default for a file type, use
**Get Info → Open with → Change All**.

The app registers `.txt`, `.md`, `.markdown`, `.json`, `.jsonc`, `.yaml`,
`.yml`, `.toml`, `.ini`, `.log`, `.csv`, `.tsv` and `.xml`.
Finder can open one or more files in the running editor or launch it with them.
Each document type entry declares `axtext.icns` for the Finder document icon.
Check the result on the target macOS version. On macOS 15.7.7, setting the
packaged app as the opener for individual `.txt`, `.md`, and `.jsonc` test files
left the icons returned by `NSWorkspace.icon(forFile:)` unchanged.

## Application icon

The macOS bundle keeps its `axtext.icns` icon in the Dock while the app is
running. The [viewport setup](../../src/ui/workspace.rs) passes an explicit
empty icon to tell eframe to keep the system icon. Omitting the icon would
select eframe's default image. A runtime PNG override can show a square Dock
icon that reverts to the rounded bundle icon on quit.
Compare the Dock icon before launch, while the packaged app runs, and after
quitting. A breakpoint on `-[NSApplication setApplicationIconImage:]`
can verify that the packaged app leaves the bundle icon in place.

Standalone launches and desktop platforms that accept a window icon use
[`axtext.png`](../../assets/app-icon/axtext.png). It has a rounded white
background with transparent pixels outside the rounded shape.

## Release versions

Use an annotated Git tag in `YYYY-MM-DD` format for the first release of a day
and append `-N` with a positive integer for later releases on the same day.
Choose the next unused revision across local and remote tags before preparing
a release. Keep published tags fixed.

| Git tag | Cargo and `axtext --version` | macOS display version | macOS build |
| --- | --- | --- | --- |
| `2026-12-08` | `2026.12.8` | `2026.12.8` | `20261208` |
| `2026-12-08-1` | `2026.12.8+1` | `2026.12.8` | `20261208.1` |

Substitute the next unused release tag for the example below. Synchronize and
verify the version metadata, commit it with the release changes, then push the
annotated tag to GitHub. Use the remote that points to the GitHub repository,
shown here as `github`. If the version files already match the tag, use the
existing release commit.

```sh
release_tag=2026-12-08
python3 scripts/release_version.py sync --tag "$release_tag"
python3 scripts/release_version.py verify --tag "$release_tag"
git add Cargo.toml Cargo.lock packaging/macos/Info.plist
git commit -m "Release axtext $release_tag"
git tag -a "$release_tag" -m "axtext $release_tag"
git push github "refs/tags/$release_tag"
```

The tagged commit must include the release workflow. Keep its matrix aligned
with CI for x86_64 and ARM64 on Windows, macOS, and Linux. The release workflow
verifies the tag and version metadata, then builds and tests all six targets
from the tagged commit with `--locked`. It runs the existing macOS app bundle
script and includes the TextMate grammars and fallback fonts in every distribution.
A separate job builds the x86_64 RPM on Rocky Linux 9 and installs and launches
it in a clean Rocky Linux 9 container. Once all six archives and the RPM are
present, the workflow publishes a GitHub Release with generated release notes
and `SHA256SUMS`.
[Release workflow](../../.github/workflows/release.yml) · [CI workflow](../../.github/workflows/ci.yml)

The release notes open with **Highlights**, a full changelog link, and changes
grouped by topic with links to individual commits. The workflow starts the
highlights after the most recently published
release in the tagged commit's history, or uses that history for the first
release. GitHub's generated notes follow the highlights.

| Platform | Files in the release |
| --- | --- |
| Windows | ZIP archives containing `axtext.exe` with its embedded icon, `grammars/`, `fonts/`, and the [file association guide](../windows/README.md) |
| macOS | ZIP archives containing an ad-hoc-signed `axtext.app` with `Contents/Resources/grammars/` and `Contents/Resources/fonts/` |
| Linux | `tar.gz` archives containing `axtext`, `grammars/` and `fonts/`, built on Ubuntu 24.04 |
| Linux RPM (x86_64) | `axtext-<tag>-linux-x86_64.rpm`, installable with `sudo dnf install ./axtext-<tag>-linux-x86_64.rpm` |

Each archive includes the axtext `LICENSE`, the file icon license under
`licenses/`, and the notices in `grammars/` and `fonts/`. In the macOS bundle
these files are under `Contents/Resources/`. Cargo uses `license-file` to point
to the project license, and the RPM `License` field uses `LicenseRef-MITNC-1.0`.

The RPM installs the binary to `/usr/bin/axtext`, grammars and fonts under
`/usr/share/axtext/`, and application and file icon licenses under
`/usr/share/licenses/axtext/`. RPM `Version` is the release date with dots and
unpadded month and day. RPM `Release` starts at `1.el9` and increases with each
same-day tag suffix. Build and smoke-test the RPM in Rocky Linux 9 to keep an
Enterprise Linux 9 library baseline for DNF installations. On Docker Desktop,
keep `TMPDIR` on the Linux
filesystem so the file persistence tests use native timestamps and attributes.

The Xvfb check allows up to two minutes for `--screenshot`. Screenshot mode
waits for 60 frames, and an idle editor can repaint only once per second.

The local macOS build script also verifies the version metadata before packaging.
