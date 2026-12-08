#!/bin/sh
set -eu

if [ "$#" -ne 1 ]; then
    printf 'Usage: sh packaging/macos/sign-app.sh <axtext.app>\n' >&2
    exit 1
fi

app_dir=$1
identifier=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$app_dir/Contents/Info.plist")
if [ "$identifier" != 'com.xinalbert.axtext' ]; then
    printf 'Refusing to sign a bundle with an unexpected axtext identifier\n' >&2
    exit 1
fi
/usr/bin/codesign --force --sign - --identifier "$identifier" --timestamp=none "$app_dir"
/usr/bin/codesign --verify --deep --strict --verbose=2 "$app_dir"
