#!/usr/bin/env bash
set -euo pipefail

# Use the runner's Ubuntu mirrors without loading its third-party repositories.
apt_options=(
    -o Dir::Etc::sourcelist=/etc/apt/sources.list.d/ubuntu.sources
    -o Dir::Etc::sourceparts=-
)

apt-get "${apt_options[@]}" -o APT::Update::Error-Mode=any update
apt-get "${apt_options[@]}" install -y --no-install-recommends \
    pkg-config libfontconfig1-dev libwayland-dev libxkbcommon-dev
