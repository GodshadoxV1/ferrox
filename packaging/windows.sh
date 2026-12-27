#!/usr/bin/env bash
# Construit, depuis Linux, dist/Ferrox-<version>-windows-x64.exe (installeur) et le .zip portable.
# Outils : Rust + cible x86_64-pc-windows-msvc, cargo-xwin, clang-cl/lld-link >= 19, cmake, ninja, makensis.
# Installer cargo-xwin par `cargo install cargo-xwin` : le binaire de PyPI (musl) met plus de vingt minutes à extraire le SDK.
# cargo-xwin télécharge le SDK Windows de Microsoft : l'utiliser revient à accepter sa licence.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD target=x86_64-pc-windows-msvc version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
export CEF_PATH=${CEF_WIN_PATH:-$root/target/cef-windows64}
packaging/fetch-cef.sh windows64 "$CEF_PATH"

# Une DLL, chargée par le lanceur de CEF qui prépare le bac à sable ; moteur C inclus, rien d'autre à installer.
RUSTFLAGS="-C target-feature=+crt-static" \
  cargo xwin rustc --locked --release --lib --crate-type cdylib --target $target

app=$root/target/windows/Ferrox
rm -rf "${app:?}"; mkdir -p "$app/locales"
cp "target/$target/release/ferrox.dll" assets/ferrox.ico "$app/"
python3 -I packaging/windows-exe.py "$CEF_PATH/bootstrap.exe" assets/ferrox.ico "$app/ferrox.exe"
cp "$CEF_PATH"/{libcef,chrome_elf,d3dcompiler_47,dxcompiler,vk_swiftshader,vulkan-1}.dll "$CEF_PATH"/*.pak \
   "$CEF_PATH"/{icudtl.dat,v8_context_snapshot.bin,vk_swiftshader_icd.json,LICENSE.txt,CREDITS.html} "$app/"
# L'interface est en français : les autres langues de Chromium ne servent à rien.
cp "$CEF_PATH"/locales/{fr,en-US}*.pak "$app/locales/"

mkdir -p dist; out=$root/dist/Ferrox-$version-windows-x64
rm -f "$out.exe" "$out-portable.zip"
makensis -V2 -INPUTCHARSET UTF8 "-DVERSION=$version" "-DAPP=$app" "-DOUT=$out.exe" packaging/windows.nsi
(cd "$app/.." && python3 -m zipfile -c "$out-portable.zip" Ferrox)
echo "$out.exe"
