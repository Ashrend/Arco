#!/usr/bin/env bash
# Build a native macOS app and sign the nested video library before the bundle.
set -euo pipefail
cd "$(dirname "$0")/.."
target="$(rustc -vV | sed -n 's/^host: //p')"
case "$target" in
  aarch64-apple-darwin) arch=arm64 ;;
  x86_64-apple-darwin) arch=x64 ;;
  *) echo "Run with a native macOS Rust toolchain." >&2; exit 1 ;;
esac
dist="$PWD/dist"
mkdir -p "$dist"
stage="$(mktemp -d "$dist/mac-build.XXXXXX")"
app="$stage/Arco.app"
contents="$app/Contents"
data="$contents/Resources/Arco_Data"
python3 packaging/build_rust.py "$target" "$contents/MacOS/Arco" || {
  status=$?
  rmdir -- "$stage"
  exit "$status"
}
mkdir -p "$contents/MacOS/Plugins" "$data"
cp apps/desktop/icons/arco.icns "$contents/Resources/"
cp LICENSE "$data/LICENSE.txt"
bash packaging/media/notices.sh "$data" "$dist" "$target"
version="$(sed -n 's/^version = "\([^"-]*\).*/\1/p' Cargo.toml | head -1)"
cat > "$contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Arco</string>
<key>CFBundleIdentifier</key><string>io.github.ashrend.arco</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleIconFile</key><string>arco.icns</string>
<key>CFBundleExecutable</key><string>Arco</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
EOF
identity="${ARCO_SIGN_IDENTITY:--}"
codesign --force --sign "$identity" "$contents/Frameworks/libarco_video.dylib"
codesign --force --sign "$identity" "$app"
codesign --verify --strict "$app"
ditto -c -k --keepParent "$app" "$dist/Arco-macos-$arch.zip"
echo "$app"
echo "$dist/Arco-macos-$arch.zip"
