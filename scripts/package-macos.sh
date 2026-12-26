#!/bin/bash
# Build a universal .app and place only its installer in dist/.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ "$(uname -s)" == Darwin ]] || { echo "Run on macOS" >&2; exit 1; }
export MACOSX_DEPLOYMENT_TARGET=12.0
export CARGO_TARGET_DIR="$PWD/target"
version=$(awk -F '"' '/^version = / {print $2; exit}' Cargo.toml)
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
id=com.liuxiaogang.xgassets
name='XG素材管理'
exe=xg-asset-manager
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
app="$work/$name.app"
bin="$app/Contents/MacOS/$exe"
res="$app/Contents/Resources"
icons="$work/AppIcon.iconset"
mkdir -p "$res" "$icons" "$app/Contents/MacOS" dist

for arch in aarch64 x86_64; do
    cargo build --locked --release --bin "$exe" --target "$arch-apple-darwin"
done
lipo -create "target/aarch64-apple-darwin/release/$exe" "target/x86_64-apple-darwin/release/$exe" -output "$bin"
lipo "$bin" -verify_arch arm64 x86_64
for n in 16 32 128 256 512; do
    sips -z "$n" "$n" assets/icon.png --out "$icons/icon_${n}x${n}.png" >/dev/null
    sips -z "$((n*2))" "$((n*2))" assets/icon.png --out "$icons/icon_${n}x${n}@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$res/AppIcon.icns"
cp LICENSE "$res/"
cp README.md "$res/"
mkdir -p "$res/docs" "$res/assets"
cp assets/icon.png assets/overview.png "$res/assets/"
cp docs/{使用指南,接口,AI,更新与诊断}.md "$res/docs/"
pwsh -NoProfile -File scripts/notices.ps1 -MacOS -OutputFile "$res/THIRD-PARTY-NOTICES.txt"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleDisplayName</key><string>$name</string>
<key>CFBundleName</key><string>$name</string>
<key>CFBundleExecutable</key><string>$exe</string>
<key>CFBundleIdentifier</key><string>$id</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleIconFile</key><string>AppIcon</string>
<key>NSHighResolutionCapable</key><true/>
<key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
<key>LSApplicationCategoryType</key><string>public.app-category.graphics-design</string>
</dict></plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict --verbose=2 "$app"
pkg="dist/$exe-$version-macos-universal.pkg"
pkgbuild --component "$app" --identifier "$id" --install-location /Applications --version "$version" "$pkg"
pkgutil --expand-full "$pkg" "$work/expanded"
payload=$(find "$work/expanded" -name "$name.app" -type d -print -quit)
test -n "$payload"
test -s "$payload/Contents/Resources/AppIcon.icns"
test -s "$payload/Contents/Resources/THIRD-PARTY-NOTICES.txt"
cmp LICENSE "$payload/Contents/Resources/LICENSE"
codesign --verify --strict "$payload"
lipo "$payload/Contents/MacOS/$exe" -verify_arch arm64 x86_64
cmp "$bin" "$payload/Contents/MacOS/$exe"
(cd dist && shasum -a 256 "$(basename "$pkg")" > "$(basename "$pkg").sha256")
echo "Universal macOS package verified: $pkg"
