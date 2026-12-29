#!/bin/sh
# Crée target/Spotilight.dmg, prêt à donner : l'app, un raccourci Applications et le mode d'emploi.
# Soloist n'y est pas : Spotify interdit de le redistribuer, l'app le télécharge chez Spotify.
set -eu
cd "$(dirname "$0")"
./Creer-App-Mac.sh
app=target/Spotilight.app
# Rien de personnel ne doit partir : refuser le moindre doute.
attendu="Contents/Info.plist
Contents/MacOS/Sillage
Contents/Resources/Licences.txt
Contents/Resources/Spotilight.icns
Contents/Resources/en.lproj/InfoPlist.strings
Contents/Resources/fr.lproj/InfoPlist.strings
Contents/_CodeSignature/CodeResources"
[ "$(cd "$app" && find Contents -type f | LC_ALL=C sort)" = "$attendu" ] ||
    { echo "Fichier inattendu dans l'app." >&2; exit 1; }
# Sur GitHub, l'utilisateur s'appelle « runner » : ne chercher que son dossier.
qui=$(id -un); [ -z "${CI:-}" ] || qui=$HOME
if grep -raqF -e "$qui" -e "$HOME" "$app"; then
    echo "Le nom d'utilisateur apparaît dans l'app." >&2
    exit 1
fi
dossier=$(mktemp -d "${TMPDIR:-/tmp}/spotilight.XXXXXX")
trap 'rm -rf "$dossier"' EXIT
ditto --norsrc --noextattr "$app" "$dossier/Spotilight.app"
codesign --verify --strict "$dossier/Spotilight.app"
cp mac/A-lire.txt "$dossier/Lisez-moi - Read me.txt"
ln -s /Applications "$dossier/Applications"
hdiutil create -quiet -ov -fs HFS+ -format UDZO -volname Spotilight -srcfolder "$dossier" target/Spotilight.dmg
hdiutil verify -quiet target/Spotilight.dmg
echo "Prêt : target/Spotilight.dmg"
