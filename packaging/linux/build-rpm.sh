#!/usr/bin/env bash
set -euo pipefail

if [[ $# != 2 ]]; then
    printf 'Usage: bash packaging/linux/build-rpm.sh <release-tag> <output.rpm>\n' >&2
    exit 2
fi

root_dir=$(cd -- "$(dirname -- "$0")/../.." && pwd)
tag=$1
output=$(realpath -m -- "$2")
python3 "$root_dir/scripts/release_version.py" verify --tag "$tag"

rpm_version=$(date -u -d "${tag:0:10}" +%Y.%-m.%-d)
revision=${tag:11}
rpm_release=$(( ${revision:-0} + 1 ))

cd "$root_dir"
export CARGO_TARGET_DIR
CARGO_TARGET_DIR=$(realpath -m -- "${CARGO_TARGET_DIR:-target}")
mkdir -p "$CARGO_TARGET_DIR" "$(dirname -- "$output")"
cargo build --release --locked
cargo test --release --locked

rpm_topdir=$(mktemp -d "$CARGO_TARGET_DIR/axtext-rpm.XXXXXXXX")
trap 'rm -rf -- "$rpm_topdir"' EXIT
rpmbuild -bb packaging/linux/axtext.spec \
    --define "_topdir $rpm_topdir" \
    --define "axtext_version $rpm_version" \
    --define "axtext_release $rpm_release" \
    --define "axtext_binary $CARGO_TARGET_DIR/release/axtext" \
    --define "axtext_source $root_dir"

packages=("$rpm_topdir"/RPMS/*/axtext-*.rpm)
if [[ ${#packages[@]} != 1 || ! -f ${packages[0]} ]]; then
    printf 'Expected one axtext RPM in %s/RPMS\n' "$rpm_topdir" >&2
    exit 1
fi
install -m644 "${packages[0]}" "$output"
