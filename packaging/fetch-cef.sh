#!/usr/bin/env bash
# Télécharge le moteur Chromium (CEF) et le range comme l'attend la crate `cef`.
# Usage : fetch-cef.sh <macosx64|macosarm64|windows64|linux64> <dossier absent ou déjà rempli>
set -euo pipefail
platform=$1 out=$2
case $platform in
  # Dernier Chromium compatible macOS 12. La crate `cef` 150 est générée pour 150.0.14 :
  # l'API est stable dans la branche, on lui déclare donc cette version.
  macosx64|macosarm64) version=150.0.21+ga61e9a5+chromium-150.0.7871.255 crate=150.0.14 ;;
  windows64|linux64)   version=158.0.7+g8900448+chromium-158.0.8127.108 crate=158.0.7 ;;
  *) echo "plateforme inconnue : $platform" >&2; exit 1 ;;
esac
# SHA-256 relevés le 27 décembre 2026 : une somme lue sur le même serveur que l'archive ne prouverait rien.
# À remplacer à chaque changement de version : sha256sum de l'archive téléchargée.
case $platform in
  macosx64)   expected=91fd8e5fcacbc3270074d46e273a154e8aeb9d84e7a0a99e4a0c7f6374a8d457 ;;
  macosarm64) expected=c76962f68931a3a43bb0f98ec89bc50ee8861984cc33d1d1e16087ea6b2d44a5 ;;
  windows64)  expected=023833365c59078555fc083642083dfdd047213bc91f2fbf54074089bfc3e9af ;;
  linux64)    expected=c3000d1c405d083ecc8607908a1c211a1ea069c208a129de32d1fdf462381085 ;;
esac
if [ -e "$out" ]; then
  grep -qsF "$version" "$out/archive.json" && exit 0
  echo "$out contient une autre version : supprimez-le puis relancez." >&2; exit 1
fi

name=cef_binary_${version}_${platform}_minimal
url=https://cef-builds.spotifycdn.com/$(sed 's/+/%2B/g' <<<"$name").tar.bz2
tmp=$(mktemp -d); trap 'rm -rf "${tmp:?}"' EXIT
echo "Téléchargement de $name"
curl -fsSL --retry 3 -o "$tmp/cef.tar.bz2" "$url"
if command -v sha256sum >/dev/null; then actual=$(sha256sum "$tmp/cef.tar.bz2"); else actual=$(shasum -a 256 "$tmp/cef.tar.bz2"); fi
[ "${actual%% *}" = "$expected" ] || { echo "Somme de contrôle incorrecte" >&2; exit 1; }

tar xjf "$tmp/cef.tar.bz2" -C "$tmp"
src=$tmp/$name
mkdir -p "$out"
mv "$src"/Release/* "$out/"
if [ -d "$src/Resources" ]; then mv "$src"/Resources/* "$out/"; fi
mv "$src"/{CMakeLists.txt,cmake,include,libcef_dll,CREDITS.html,LICENSE.txt} "$out/"
printf '{"type":"minimal","name":"cef_binary_%s","sha1":"","sha256":"%s","fichier":"%s"}\n' "$crate" "$expected" "$name" >"$out/archive.json"
