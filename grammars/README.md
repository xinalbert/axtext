# axtext TextMate grammars

axtext reads `.tmLanguage.json` from disk at startup. It selects a grammar by
exact filename, longest matching extension, or the grammar's `firstLineMatch`,
in that order. The current tab's language button and **Set Syntax…** let you
override detection or switch to **Plain Text**.

The repository provides R, Rust, Python, JavaScript, TypeScript, C, C++,
Shell, JSON, HTML, Markdown, YAML, CSS and XML grammars, with supporting
grammars and selected injections.

## Add a grammar

Put a loose `.tmLanguage.json` file in a grammar directory. Its `scopeName`
identifies it, `name` supplies the display label, and optional `fileTypes`
associate extensions. For instance, `"fileTypes": ["xyz"]` enables automatic
selection for `sample.xyz`. Restart axtext after changing the files.

To reuse a VS Code grammar package, put its directory directly under
`grammars/` with the `package.json` and its relative grammar paths intact.
axtext reads `contributes.languages` for aliases, extensions and exact
filenames, and `contributes.grammars` for paths, scopes and `injectTo`.
Copy grammars referenced by an `include` into the catalog as well.
Loose injection files can declare an `injectTo` array alongside their
`injectionSelector`. VS Code extension code is never needed for grammar
loading.

These directories are read in this order. Later registrations can override
earlier ones.

1. `grammars/` beside the executable, for standalone installations.
2. `grammars/` in the launch directory, including the repository's assets
   when running Cargo from the repository root.
3. On macOS and Linux, `$XDG_CONFIG_HOME/axtext/grammars/` or
   `~/.config/axtext/grammars/`. On Windows, `%APPDATA%\axtext\grammars\`.

Copy this directory beside the executable when distributing a standalone build
with the repository's grammar set. Tabs with no matching grammar use the plain
text palette. Large-file mode uses plain text layout to keep scrolling responsive.

## Sources and licenses

These assets come from the VS Code extensions at commit
`397ab50eab36d78e1ccf8786e80a198dbf2839f2`. The `package.json` files retain
the language and grammar fields axtext uses, with a few existing axtext file
associations carried over. The JavaScript regex grammar was
converted from its original plist to JSON. The VS Code license and applicable
upstream notices are included with these files.
[VS Code extensions](https://github.com/microsoft/vscode/tree/397ab50eab36d78e1ccf8786e80a198dbf2839f2/extensions) · [License](LICENSE.txt) · [Third-party notices](ThirdPartyNotices.txt)
