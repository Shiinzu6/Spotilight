#!/bin/sh
# Depuis un Mac : compile Spotilight.exe (Windows x64) et crée target/Spotilight-Windows.zip.
# La première fois, télécharge llvm-mingw (outils libres, 120 Mo) dans target/outils
# et la bibliothèque Rust pour Windows. Sur un PC, « cargo build --release » suffit.
set -eu
cd "$(dirname "$0")"
nom=llvm-mingw-20261215-ucrt-macos-universal
empreinte=b4351e7d29b9b0a706802a29e9006b0c617e06608d8d781d521d463c783bf46c
cible=x86_64-pc-windows-gnullvm
outils="$PWD/target/outils"
if [ ! -x "$outils/$nom/bin/llvm-rc" ]; then
    mkdir -p "$outils"
    curl -fsSL -o "$outils/$nom.tar.xz" \
        "https://github.com/mstorsjo/llvm-mingw/releases/download/20261215/$nom.tar.xz"
    echo "$empreinte  $outils/$nom.tar.xz" | shasum -a 256 -c -
    tar -xJf "$outils/$nom.tar.xz" -C "$outils"
    rm "$outils/$nom.tar.xz"
fi
bin="$outils/$nom/bin"
rustup target add "$cible"
case $(xcode-select -p) in
    */CommandLineTools) [ -n "${SDKROOT:-}" ] || export SDKROOT=/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk ;;
esac
export PATH="$bin:$PATH" RC="$bin/llvm-rc"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER="$bin/x86_64-w64-mingw32-clang"
# Un seul fichier, sans aucun chemin de ce Mac.
export RUSTFLAGS="-C target-feature=+crt-static --remap-path-prefix=$HOME=/build --remap-path-prefix=$PWD=/sillage"
cargo build --release --locked --target "$cible" --target-dir target/win
exe="target/win/$cible/release/sillage.exe"
# Sur GitHub, l'utilisateur s'appelle « runner » : ne chercher que son dossier.
qui=$(id -un); [ -z "${CI:-}" ] || qui=$HOME
# L'adresse publique du dépôt, qui sert aux mises à jour, est permise.
if LC_ALL=C sed 's|/Shiinzu6/Spotilight||g' "$exe" | grep -aqiF -e "$qui" -e "$HOME"; then
    echo "Le nom d'utilisateur apparaît dans l'app." >&2
    exit 1
fi
dossier=$(mktemp -d "${TMPDIR:-/tmp}/spotilight.XXXXXX")
trap 'rm -rf "$dossier"' EXIT
mkdir "$dossier/Spotilight"
cp "$exe" "$dossier/Spotilight/Spotilight.exe"
# Bloc-notes : BOM et fins de ligne Windows.
{ printf '\357\273\277'; sed 's/$/\r/' mac/A-lire-Windows.txt; } >"$dossier/Spotilight/Read me.txt"
python3 outils/licences.py "$cible" "$dossier/Spotilight/Licences.txt" assets/glass/LICENSES.txt \
    assets/fonts/inter/OFL.txt assets/fonts/figtree/OFL.txt \
    "$outils/$nom/LICENSE.TXT" "$(rustc --print sysroot)/share/doc/rust/licenses/MIT.txt"
rm -f target/Spotilight-Windows.zip
(cd "$dossier" && zip -qrX zip.zip Spotilight)
mv "$dossier/zip.zip" target/Spotilight-Windows.zip
echo "Prêt : target/Spotilight-Windows.zip"
