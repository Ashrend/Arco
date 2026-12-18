#!/usr/bin/env bash
# Build the portable Linux distribution, mirroring packaging/windows.ps1.
#
# Windows packages must be produced on a Windows MSVC host with packaging/windows.ps1;
# this script only covers the Linux target.
set -euo pipefail

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

target="$(rustc -vV | sed -n 's/^host: //p')"
case "$target" in
  x86_64-unknown-linux-gnu) arch=x64 ;;
  aarch64-unknown-linux-gnu) arch=arm64 ;;
  *) echo "Run the Linux packager with a Linux Rust toolchain (got $target)." >&2; exit 1 ;;
esac

version="$(git describe --tags --always --dirty 2>/dev/null || echo 0.1.0)"
dist="dist"
app="$dist/Arco"
data="$app/Arco_Data"

rm -rf -- "$data"
cargo build --locked --release --package arco
mkdir -p "$data" "$app/Background" "$app/Skin" "$app/Tool"

# Without an explicit --target the host build lands in target/release, so check both.
binary=""
for candidate in "target/$target/release/arco" "target/release/arco"; do
  if [ -f "$candidate" ]; then binary="$candidate"; break; fi
done
[ -n "$binary" ] || { echo "release binary not found under target/" >&2; exit 1; }
cp "$binary" "$app/Arco"
cp LICENSE "$data/LICENSE.txt"
(
  cd assets
  find fonts hud skins/Arco -type f ! -path 'skins/Arco/Playfield/Note/Flick.png' \
    -exec cp --parents -t "$root/$data" -- {} +
  cp -- user-agreement*.txt "$root/$data"
)

bash packaging/media/notices.sh "$data" "$dist" "$target"

# Archive only the shipped files, so an unpacked copy with user skins stays out of the zip.
archive="$dist/Arco-linux-$arch.zip"
rm -f "$archive"
(
  cd "$dist"
  zip -q -X "Arco-linux-$arch.zip" Arco/Arco Arco/Background/ Arco/Skin/ Arco/Tool/
  zip -q -X -D -r "Arco-linux-$arch.zip" Arco/Arco_Data
)

echo "$app/Arco"
echo "$archive"
unzip -l "$archive" | tail -3
