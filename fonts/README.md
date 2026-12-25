# Fallback fonts

axtext uses the fonts in this directory for glyphs the active font family and
native system fonts cannot supply. Release archives include this directory
alongside `grammars/`. The font files are distributed as published upstream.

## Add or replace a font

Put `.ttf` or `.otf` files directly in one of these directories. axtext checks
them in this order when it starts.

1. The user configuration directory, `$XDG_CONFIG_HOME/axtext/fonts/` or
   `~/.config/axtext/fonts/` on macOS and Linux, and `%APPDATA%\axtext\fonts\`
   on Windows.
2. `fonts/` in the working directory from which axtext was launched.
3. `fonts/` beside the executable.
4. `Contents/Resources/fonts/` inside the macOS application bundle.

A file with the same name in a higher-priority directory replaces the shipped
file when it can be read and parsed. axtext reads font data on demand and keeps
it for the session. Restart axtext after making changes.

## Sources and licenses

| Font | Coverage | Source | License notices |
| --- | --- | --- | --- |
| Symbols Nerd Font Mono 3.4.0 | Developer, terminal and other private-use icons | [Nerd Fonts Symbols Only](https://github.com/ryanoasis/nerd-fonts/tree/v3.4.0/patched-fonts/NerdFontsSymbolsOnly) | [Symbols Only license and glyph-set notices](licenses/nerd-fonts), [upstream license audit](https://github.com/ryanoasis/nerd-fonts/blob/v3.4.0/license-audit.md) |
| Noto Sans Symbols 2 2.008 | Unicode symbols, including legacy computing and chess symbols | [Google Fonts](https://github.com/google/fonts/tree/7b6724ac7ececc713e9ba93af309f7520c9a80a3/ofl/notosanssymbols2) | [SIL Open Font License 1.1](licenses/noto-sans-symbols-2.txt) |
| Noto Sans Symbols 2.003 | Archaic Roman numerals, turned digits, enclosed characters and other symbols | [Google Fonts](https://github.com/google/fonts/tree/8b0a1d0f5983c89bc2b93f1b5fb55f9e252744b5/ofl/notosanssymbols) | [SIL Open Font License 1.1](licenses/noto-sans-symbols.txt) |
| Noto Music 2.004 | Musical symbols, including clefs and combining stems and flags | [Google Fonts](https://github.com/google/fonts/tree/76321256001b61f49827d5176183cca77823bea6/ofl/notomusic) | [SIL Open Font License 1.1](licenses/noto-music.txt) |
