# axtext on Windows

Extract the ZIP to the folder where you want to keep axtext. Run `axtext.exe`
from that folder so it can find the bundled fonts and grammars.

## File associations and Explorer icons

In PowerShell, change to the extracted folder and run:

```powershell
.\axtext.exe --register-file-types
```

Open **Settings → Apps → Default apps**, search for **axtext**, and choose the
extensions that should open with it. Explorer uses the axtext icon for those
registered file types once axtext is their default handler.

The command registers `.txt`, `.log`, `.md`, `.markdown`, `.csv`, `.tsv`,
`.json`, `.jsonc`, `.xml`, `.yaml`, `.yml`, `.toml`, and `.ini` for the
current Windows account. Run it again after moving the application to update
the paths. To remove the registration, choose any replacement defaults in
Windows Settings and run:

```powershell
.\axtext.exe --unregister-file-types
```

## Build and verify the icon

Cargo embeds `assets/app-icon/axtext.ico` through `axtext.rc`, using the Windows
SDK resource compiler on a native MSVC build and `llvm-rc` when
cross-compiling with `cargo xwin`. Keep the resource script beside its icon so
both compilers can resolve the relative icon path. When updating the Windows
icon, regenerate all sizes from the application PNG:

```sh
magick assets/app-icon/axtext.png -define icon:auto-resize=256,128,64,48,32,24,16 assets/app-icon/axtext.ico
```

Use `llvm-readobj --coff-resources axtext.exe` on a built executable and check
for `GROUP_ICON` and its seven `ICON` resources. On Windows, register the file
types and select axtext for one extension. Check its icon in Explorer and
double-click a file with that extension to verify the association.
