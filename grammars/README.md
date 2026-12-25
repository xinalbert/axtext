# axtext TextMate grammars

axtext reads `.tmLanguage.json` from disk at startup. It selects a grammar by
exact filename, filename pattern, longest matching extension, or first line,
in that order. The current tab's language button and **Set Syntax…** let you
override detection or switch to **Plain Text**.

The bundled grammars cover C, C++, C#, Clojure, Dart, F#, Go, Groovy, Java,
JavaScript, Julia, Lua, Objective-C, Objective-C++, Perl, PHP, Python, R,
Raku, Ruby, Rust, SQL, Starlark (`.star`), Swift, TypeScript, PowerShell,
Shell and Windows Batch.
They also cover CSS, Less, SCSS, HTML, XML, JSON, YAML, TOML, Markdown,
TeX, LaTeX, BibTeX, Dockerfiles, Makefiles, dotenv, diffs and Git files.

The simulation grammars cover PDB (`.pdb`, `.ent`), GROMACS MDP (`.mdp`),
GROMACS topology (`.itp`, `.top`), AMBER topology (`.prmtop`, `.parm7`),
AMBER ASCII coordinates (`.inpcrd`, `.rst7`, `.restrt`), LEaP (`.leap`, `.leapin`,
`leap.in`, `tleap.in`, and `leaprc*`), and Packmol (`.packmol` and filenames
such as `packmol.inp` and `packmol_example.inp`). Use **Set Syntax…** to select
**AMBER LEaP** or **Packmol** for generically named `.in` and `.inp` files.

## Add a grammar

Put a loose `.tmLanguage.json` file in a grammar directory. Its `scopeName`
identifies it, `name` supplies the display label, and optional `fileTypes`
associate extensions. For instance, `"fileTypes": ["xyz"]` enables automatic
selection for `sample.xyz`. Restart axtext after changing the files.

To reuse a VS Code grammar package, put its directory directly under
`grammars/` with the `package.json` and its relative grammar paths intact.
axtext reads `contributes.languages` for aliases, extensions, `filenames`,
`filenamePatterns` and `firstLine`, and `contributes.grammars` for paths,
scopes and `injectTo`. Patterns without `/` match the filename. Patterns
with `/` match the path. A grammar's `firstLineMatch` takes precedence over
the package's `firstLine` for that grammar.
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

Most assets come from the VS Code extensions at commit
`397ab50eab36d78e1ccf8786e80a198dbf2839f2`. The `package.json` files retain
the language and grammar fields axtext uses, with a few existing axtext file
associations carried over. The JavaScript regex grammar was
converted from its original plist to JSON. The VS Code license and applicable
upstream notices are included with these files.
[VS Code extensions](https://github.com/microsoft/vscode/tree/397ab50eab36d78e1ccf8786e80a198dbf2839f2/extensions) · [License](LICENSE.txt) · [Third-party notices](ThirdPartyNotices.txt)

The TOML grammars come from Taplo at commit
`08f343be02ce1b20296470396a42f0fa47820449`.
[Taplo grammar sources](https://github.com/tamasfe/taplo/tree/08f343be02ce1b20296470396a42f0fa47820449/editors/vscode) · [Taplo license](toml/LICENSE)
