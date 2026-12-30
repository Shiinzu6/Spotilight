#!/bin/sh
# Compile et signe Spotilight.app dans target/. Avec « --installer », la copie dans ~/Applications.
# Les autres arguments vont à cargo, par exemple --features mesures.
set -eu
cd "$(dirname "$0")"
install=
if [ "${1:-}" = "--installer" ]; then install=1; shift; fi
sdk=/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk
# Avec les outils en ligne de commande seuls, prendre le SDK assorti à l'éditeur de liens.
case $(xcode-select -p) in */CommandLineTools) [ -n "${SDKROOT:-}" ] || export SDKROOT="$sdk" ;; esac
# Aucun chemin de ce Mac, donc aucun nom d'utilisateur, dans l'app livrée.
export RUSTFLAGS="--remap-path-prefix=$HOME=/build --remap-path-prefix=$PWD=/sillage"
# Le dessin est fait par le processeur : privilégier la vitesse.
CARGO_PROFILE_RELEASE_OPT_LEVEL=3 MACOSX_DEPLOYMENT_TARGET=14.2 cargo build --release --locked --target aarch64-apple-darwin "$@"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
app=target/Spotilight.app
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
sed "s/VERSION/$version/" mac/Info.plist >"$app/Contents/Info.plist"
cp assets/Spotilight.icns "$app/Contents/Resources/"
# Demandes d'autorisation de macOS dans chaque langue.
for langue in fr en; do
    mkdir -p "$app/Contents/Resources/$langue.lproj"
    cp "mac/$langue.lproj/InfoPlist.strings" "$app/Contents/Resources/$langue.lproj/"
done
python3 outils/licences.py aarch64-apple-darwin "$app/Contents/Resources/Licences.txt" \
    assets/glass/LICENSES.txt assets/fonts/inter/OFL.txt assets/fonts/figtree/OFL.txt "$(rustc --print sysroot)/share/doc/rust/licenses/MIT.txt"
# L'exécutable, l'identifiant et les données gardent le nom « Sillage » : les
# réglages, le Trousseau et les autorisations de macOS suivent.
# Un nouveau fichier : macOS mémorise la signature de l'ancien.
rm -f "$app/Contents/MacOS/Sillage"
cp target/aarch64-apple-darwin/release/sillage "$app/Contents/MacOS/Sillage"
signer="$HOME/Library/Application Support/Sillage-signature/signer.sh"
if [ -f "$signer" ]; then
    # Identité stable : macOS garde les autorisations d'une version à l'autre.
    bash "$signer" "$app"
else
    echo "Identité locale absente : signature provisoire, macOS redemandera les autorisations."
    codesign --force --sign - "$app"
fi
codesign --verify --strict "$app"
if [ -n "$install" ]; then
    if pgrep -f "Applications/(Sillage|Spotilight).app/Contents/MacOS/Sillage" >/dev/null; then
        echo "Quitte Spotilight avant de l'installer." >&2
        exit 1
    fi
    mkdir -p "$HOME/Applications"
    ditto "$app" "$HOME/Applications/Spotilight.app"
    echo "Installé dans $HOME/Applications/Spotilight.app"
fi
