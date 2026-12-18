#!/usr/bin/env bash
# Called by the Linux and macOS packagers from the repository root.
set -euo pipefail
data="$1"
dist="$2"
target="$3"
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

python3 packaging/media/build.py --install "$data" --source-dir "$dist"
