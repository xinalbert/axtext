#!/bin/sh
set -eu

root_dir=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
python3 "$root_dir/scripts/release_version.py" verify
app_dir=${1:-"$root_dir/dist/axtext.app"}
case "$app_dir" in
    /*) ;;
    *) app_dir="$(pwd)/$app_dir" ;;
esac
case "$app_dir" in
    *.app) ;;
    *) printf 'Expected a destination ending in .app: %s\n' "$app_dir" >&2; exit 1 ;;
esac

binary_path=${AXTEXT_BINARY_PATH:-"$root_dir/target/release/axtext"}
case "$binary_path" in
    /*) ;;
    *) binary_path="$root_dir/$binary_path" ;;
esac
if [ -z "${AXTEXT_BINARY_PATH:-}" ]; then
    cargo build --release --locked --manifest-path "$root_dir/Cargo.toml" --target-dir "$root_dir/target"
fi
if [ ! -x "$binary_path" ]; then
    printf 'axtext executable does not exist: %s\n' "$binary_path" >&2
    exit 1
fi

parent=$(dirname -- "$app_dir")
mkdir -p "$parent"
stage=$(mktemp -d "$parent/.axtext-app.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT

bundle="$stage/axtext.app"
contents="$bundle/Contents"
mkdir -p "$contents/MacOS" "$contents/Resources/licenses"
cp -X "$binary_path" "$contents/MacOS/axtext"
cp -X "$root_dir/packaging/macos/Info.plist" "$contents/Info.plist"
cp -X "$root_dir/assets/app-icon/axtext.icns" "$contents/Resources/axtext.icns"
cp -X "$root_dir/LICENSE" "$contents/Resources/LICENSE"
cp -X "$root_dir/assets/file-icons/LICENSE" "$contents/Resources/licenses/catppuccin-icons.txt"
cp -RX "$root_dir/assets/fonts/licenses" "$contents/Resources/licenses/fonts"
cp -RX "$root_dir/grammars" "$contents/Resources/grammars"
/usr/bin/plutil -lint "$contents/Info.plist"
sh "$root_dir/packaging/macos/sign-app.sh" "$bundle"

if [ -e "$app_dir" ] || [ -L "$app_dir" ]; then
    installed_id=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$app_dir/Contents/Info.plist")
    if [ "$installed_id" != 'com.xinalbert.axtext' ] || [ -L "$app_dir" ]; then
        printf 'Refusing to replace an unexpected application: %s\n' "$app_dir" >&2
        exit 1
    fi
    mv -- "$app_dir" "$stage/previous.app"
fi
if ! mv -- "$bundle" "$app_dir"; then
    if [ -d "$stage/previous.app" ]; then
        mv -- "$stage/previous.app" "$app_dir" || trap - EXIT
    fi
    exit 1
fi
printf 'Created %s\n' "$app_dir"
