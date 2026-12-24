#!/usr/bin/env bash
# Called by the Linux and macOS packagers from the repository root.
set -euo pipefail
data="$1"
dist="$2"
target="$3"
python3 packaging/runtime.py "$data" "$target"
python3 packaging/media/build.py --install "$data" --source-dir "$dist"
