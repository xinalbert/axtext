# Sidebar icons

The icons come from [Catppuccin for VS Code](https://github.com/catppuccin/vscode-icons),
distributed as [`@iconify-json/catppuccin@1.2.17`](https://www.npmjs.com/package/@iconify-json/catppuccin/v/1.2.17).
Terax-AI uses the same package. See the [MIT license](LICENSE).

Each PNG contains the upstream Macchiato icon on the left and a Latte version
on the right. The light variant replaces Catppuccin colors with their
counterparts from the [official palette](https://github.com/catppuccin/palette).
The SVGs were rasterized into 32 px square tiles with a 1 px transparent
border around each tile. egui draws them at 16 logical points.

The [sidebar icon mapping](../../src/view/sidebar/icons.rs) selects the
bundled icons by file or folder name.
