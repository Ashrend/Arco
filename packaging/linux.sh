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

# Same notice set as the Windows packager, so both archives carry identical attribution.
notices="$data/ThirdPartyNotices.txt"
: > "$notices"
add_notice() {
  printf '\n===== %s =====\n\n' "$1" >> "$notices"
  cat "$2" >> "$notices"
}
add_notice 'Desktop font sources and checksums' assets/fonts/README.md
add_notice 'Inter' assets/fonts/OFL-Inter.txt
add_notice 'IBM Plex Sans SC / TC / JP' assets/fonts/OFL-IBMPlex.txt
add_notice 'Song info HUD fallback' assets/hud/NOTICE.txt
for file in README.md LICENSE LICENSE.texture Fonts/OFL-Exo.txt Fonts/OFL-NotoSans.txt \
            Icon/LICENSE-MDI.txt Icon/LICENSE-Apache-2.0.txt; do
  add_notice "Skin/$file" "assets/skins/Arco/$file"
done

# Runtime dependency licences, resolved the same way windows.ps1 does.
metadata="$(cargo metadata --locked --format-version 1 --filter-platform "$target")"
deps="$(cargo tree --locked --package arco --target "$target" --edges normal --prefix none --format '{p}')"
printf '%s' "$metadata" | python3 -c '
import json, sys
meta = json.load(sys.stdin)
used = set()
for line in sys.argv[1].splitlines():
    parts = line.split()
    if len(parts) >= 2 and parts[1].startswith("v"):
        used.add(parts[0] + " " + parts[1][1:])
out = []
for pkg in sorted(meta["packages"], key=lambda p: (p["name"], p["version"])):
    key = pkg["name"] + " " + pkg["version"]
    if not pkg.get("source") or key not in used:
        continue
    out.append("===== %s =====\n%s\n%s" % (key, pkg.get("license") or "", pkg.get("repository") or ""))
print("\n\n".join(out))
' "$deps" >> "$notices"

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
