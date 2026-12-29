#!/bin/sh
# Crée target/Spotilight.dmg, prêt à donner : une fenêtre où glisser l'app dans Applications.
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
python3 outils/dmg.py "$app" target/Spotilight.dmg
echo "Prêt : target/Spotilight.dmg"
