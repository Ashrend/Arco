#!/usr/bin/env bash
# Package the bundled third-party skin as a standalone, redistributable pack.
#
# The skin is already embedded in the executable at compile time, so this archive is
# for overriding and customizing: extract it into the `Skin` folder next to the
# executable, or point Settings -> Skin at the extracted folder.
#
# The pack carries its own licences and attribution. Nothing here is extracted from
# Arcaea; see assets/skins/Arco/README.md for the upstream provenance.
set -euo pipefail

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

skin="assets/skins/Arco"
[ -d "$skin" ] || { echo "missing $skin" >&2; exit 1; }

version="$(git describe --tags --always --dirty 2>/dev/null || echo 0.1.0)"
dist="dist"
stage="$dist/.skin-stage"
archive="$dist/Arco-skin-${version//\//-}.zip"

rm -rf "$stage"
mkdir -p "$stage/Skin" "$dist"
# Only package tracked skin files, not local overrides or developer artifacts.
# The excluded Flick is generated at runtime; it can still be supplied externally.
git ls-files -z -- "$skin" "assets/skins/Arcade-Go" ":(exclude)$skin/Playfield/Note/Flick.png" ":(exclude)assets/skins/Arcade-Go/Playfield/Note/Flick.png" |
  while IFS= read -r -d '' file; do
    file="$skin/${file#assets/skins/*/}"
    destination="$stage/Skin/${file#"$skin/"}"
    mkdir -p -- "$(dirname -- "$destination")"
    cp -- "$file" "$destination"
  done

# `SkinAssets::pack_label` reads this to show a name in Settings -> Skin.
cat > "$stage/Skin/skin.json" <<EOF
{
  "name": "Arco 默认皮肤",
  "version": "$version",
  "upstream": "Arcade-Plus v0.6.11 d157e35cbc3af869094775333a89cf0918aac166",
  "license": "MIT (models) / CC BY 4.0 (textures) / SIL OFL 1.1 (fonts) / Apache-2.0 (icons)",
  "attribution": "See README.md, LICENSE, LICENSE.texture and the per-folder licence files."
}
EOF

rm -f "$archive"
(cd "$stage" && zip -q -r -X "$root/$archive" Skin)

# The manifest is generated, so it is not part of the checked-in skin.
rm -rf "$stage"

echo "$archive"
unzip -l "$archive" | tail -3
