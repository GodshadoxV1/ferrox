#!/usr/bin/env bash
# Construit dist/Ferrox-<version>-macos-<arch>.dmg (macOS 12 Monterey et suivants).
# Usage : packaging/macos.sh <x86_64|aarch64>   (x86_64 : Mac Intel, aarch64 : Mac M1 et suivants)
#
# Sur un Mac : outils de ligne de commande Xcode, Rust, cmake, ninja.
# Sous Linux : Rust, zig, cargo-zigbuild, llvm-ar, genisoimage, png2icns, rcodesign.
# SIGN_ID="Developer ID Application: …" signe pour distribution ; sinon signature locale (ad hoc).
set -euo pipefail
cd "$(dirname "$0")/.."
arch=${1:?x86_64 ou aarch64}
case $arch in x86_64) cef=macosx64 ;; aarch64) cef=macosarm64 ;; *) echo "architecture inconnue" >&2; exit 1 ;; esac
root=$PWD target=$arch-apple-darwin version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
export CEF_PATH=${CEF_MAC_PATH:-$root/target/cef-$cef} MACOSX_DEPLOYMENT_TARGET=12.0
packaging/fetch-cef.sh "$cef" "$CEF_PATH"

# Chromium 150 est le dernier à accepter macOS 12 : le projet est copié pour ne pas
# rétrograder le Cargo.lock commun, qui suit la dernière version (Windows).
work=$root/target/macos-$arch; mkdir -p "$work"
rm -rf "${work:?}/src" "${work:?}/assets"; cp -R Cargo.toml src assets "$work/"
cp packaging/macos.lock "$work/Cargo.lock"

build=(cargo build)
if [ "$(uname)" != Darwin ]; then
  # Ni SDK Apple ni Xcode : bibliothèques d'import minimales, et zig comme éditeur de liens.
  python3 packaging/macos-cross/stubs.py "$work/sdk"
  export SDKROOT=$work/sdk CMAKE=$root/packaging/macos-cross/cmake
  build=(cargo zigbuild)
fi
(cd "$work" && CARGO_TARGET_DIR=$work/target "${build[@]}" --locked --release --bin ferrox --target "$target")
binary=$work/target/$target/release/ferrox

stage=$work/dmg app=$work/dmg/Ferrox.app
rm -rf "${stage:?}"; mkdir -p "$app/Contents/"{MacOS,Resources,Frameworks}

plist() { # exécutable, identifiant, entrées supplémentaires
  cat <<XML
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>$1</string>
<key>CFBundleDisplayName</key><string>$1</string>
<key>CFBundleExecutable</key><string>$1</string>
<key>CFBundleIdentifier</key><string>$2</string>
<key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>$version</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleDevelopmentRegion</key><string>fr</string>
<key>LSMinimumSystemVersion</key><string>12.0</string>
<key>LSEnvironment</key><dict><key>MallocNanoZone</key><string>0</string></dict>
<key>NSSupportsAutomaticGraphicsSwitching</key><true/>
$3
</dict></plist>
XML
}

cp "$binary" "$app/Contents/MacOS/Ferrox"
plist Ferrox org.ferrox.navigateur '
<key>NSPrincipalClass</key><string>NSApplication</string>
<key>NSHighResolutionCapable</key><true/>
<key>CFBundleIconFile</key><string>ferrox.icns</string>
<key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
<key>LSFileQuarantineEnabled</key><true/>
<key>NSCameraUsageDescription</key><string>Un site que vous visitez veut utiliser la caméra.</string>
<key>NSMicrophoneUsageDescription</key><string>Un site que vous visitez veut utiliser le micro.</string>
<key>NSLocationUsageDescription</key><string>Un site que vous visitez veut connaître votre position.</string>
<key>NSBluetoothAlwaysUsageDescription</key><string>Un site que vous visitez veut utiliser le Bluetooth.</string>
<key>CFBundleURLTypes</key><array><dict>
  <key>CFBundleURLName</key><string>Page web</string>
  <key>CFBundleURLSchemes</key><array><string>http</string><string>https</string></array>
</dict></array>
<key>CFBundleDocumentTypes</key><array><dict>
  <key>CFBundleTypeName</key><string>Page web</string>
  <key>CFBundleTypeRole</key><string>Viewer</string>
  <key>LSItemContentTypes</key><array><string>public.html</string><string>public.xhtml</string></array>
</dict></array>' >"$app/Contents/Info.plist"

framework="Chromium Embedded Framework.framework"
cp -R "$CEF_PATH/$framework" "$app/Contents/Frameworks/"
# L'interface est en français : les autres langues de Chromium ne servent à rien.
find "$app/Contents/Frameworks/$framework/Resources" -name '*.lproj' ! -name 'fr*' ! -name 'en*' -prune -exec rm -r {} +
for kind in "" " (Alerts)" " (GPU)" " (Plugin)" " (Renderer)"; do
  helper=$app/Contents/Frameworks/Ferrox\ Helper$kind.app
  suffix=$(tr -d ' ()' <<<"$kind" | tr '[:upper:]' '[:lower:]')
  mkdir -p "$helper/Contents/MacOS"
  cp "$binary" "$helper/Contents/MacOS/Ferrox Helper$kind"
  plist "Ferrox Helper$kind" "org.ferrox.navigateur.helper${suffix:+.$suffix}" '<key>LSUIElement</key><true/>' >"$helper/Contents/Info.plist"
done
cp "$CEF_PATH/CREDITS.html" "$CEF_PATH/LICENSE.txt" "$app/Contents/Resources/"
cp assets/ferrox.icns "$app/Contents/Resources/"

entitlements=$root/packaging/macos.entitlements
if [ "$(uname)" = Darwin ]; then
  id=${SIGN_ID:--} opts=(--force --timestamp=none)
  [ "$id" = - ] || opts=(--force --timestamp --options runtime)
  # De l'intérieur vers l'extérieur, comme l'exige codesign.
  find "$app/Contents/Frameworks/$framework/Libraries" -name '*.dylib' -exec codesign "${opts[@]}" -s "$id" {} \;
  codesign "${opts[@]}" -s "$id" "$app/Contents/Frameworks/$framework"
  for helper in "$app/Contents/Frameworks/"*.app; do codesign "${opts[@]}" --entitlements "$entitlements" -s "$id" "$helper"; done
  codesign "${opts[@]}" --entitlements "$entitlements" -s "$id" "$app"
  codesign --verify --deep --strict "$app"
else
  rcodesign sign "$app"
fi

ln -s /Applications "$stage/Applications"
mkdir -p dist; dmg=$root/dist/Ferrox-$version-macos-$arch.dmg; rm -f "$dmg"
if [ "$(uname)" = Darwin ]; then
  hdiutil create -volname Ferrox -srcfolder "$stage" -format UDZO "$dmg"
else
  genisoimage -quiet -D -l -V Ferrox -no-pad -r -dir-mode 0755 -apple -o "$dmg" "$stage"
fi
echo "$dmg"
