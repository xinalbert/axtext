# axtext

<img src="assets/app-icon/axtext.png" alt="axtext application icon" width="96" height="96">

axtext is a desktop text and code editor for macOS, Windows and Linux, written
in Rust. It supports multiple tabs and split panes, multi-caret editing, regex
search and replace, code folding, and TextMate syntax highlighting.

## Get started

- **Download** from [GitHub Releases](https://github.com/xinalbert/axtext/releases) for your platform.
- **Windows** — extract the ZIP and run `axtext.exe`. See [Windows setup](packaging/windows/README.md)
  to register axtext for text files and show its icon on associated documents.
- **Install the x86_64 Linux RPM with DNF** by downloading the release's `.rpm`
  and running `sudo dnf install ./axtext-<tag>-linux-x86_64.rpm`, replacing
  `<tag>` with the downloaded release tag. The build targets Enterprise Linux 9.
- **Run from source** with Rust 1.95 or newer, from the repository root.

  ```sh
  cargo run --locked
  cargo run --locked -- path/to/file.rs
  ```

- **Build a macOS app** with `sh packaging/macos/build-app.sh`. The script writes
  `dist/axtext.app`. See the [macOS packaging guide](packaging/macos/README.md).

## Common actions

- **Command palette** — ⌘⇧P on macOS or Ctrl+Shift+P on Windows and Linux.
- **Open a folder** — File → Open Folder.
- **Settings** — axtext → Settings on macOS, File → Settings on Windows and Linux.
  Save to apply changes to all open windows.

## Documentation

| Guide | Covers |
| --- | --- |
| [Editor guide](docs/editor.md) | Search, editing, files and recovery, diffs, CSV/TSV preview, and Git |
| [Settings reference](docs/settings.md) | Preferences, themes, language, invisible characters, snippets, and external commands |
| [Keyboard shortcuts](docs/shortcuts.md) | Default shortcuts by platform and how to customize them |
| [Development guide](docs/development.md) | Build, test, screenshots, localization, and the source map |

## License

axtext is licensed under the [MIT + NO CLAUDE License (MITNC-1.0)](LICENSE). The bundled
[TextMate grammars](grammars/README.md#sources-and-licenses),
[file icons](assets/file-icons/LICENSE), and [fallback fonts](fonts/README.md#sources-and-licenses)
carry their own license notices.
