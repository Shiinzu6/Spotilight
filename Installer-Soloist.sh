#!/bin/sh
# Installation ou mise à jour du moteur officiel sur Mac, pour cet utilisateur uniquement.
# Usage : sh Installer-Soloist.sh (Spotilight fermé).
set -eu
PATH=/usr/bin:/bin:/usr/sbin:/sbin
engine="$HOME/Library/Application Support/Sillage/engine"
if [ "${1:-}" != "-FromSillage" ] && pgrep -x soloist >/dev/null; then
    echo "Ferme Spotilight avant la mise à jour." >&2
    exit 1
fi
package=$(mktemp -d "${TMPDIR:-/tmp}/sillage.XXXXXX")
clean() {
    # Ne retirer que les fichiers connus de cette exécution.
    rm -f "$package/soloist.tar.gz" "$package/soloist" "$package/CHANGELOG.md" \
        "$package/THIRD_PARTY_LICENSES.txt"
    rmdir "$package" 2>/dev/null || true
}
trap clean EXIT
curl --fail --silent --show-error --proto '=https' --max-time 120 \
    --output "$package/soloist.tar.gz" \
    https://soloist-builds.spotifycdn.com/soloist_release_osx_arm64.tar.gz
tar -xzf "$package/soloist.tar.gz" -C "$package" soloist CHANGELOG.md THIRD_PARTY_LICENSES.txt
# Développeur identifié par Apple, équipe de Spotify.
if ! codesign --verify --strict \
    -R '=anchor apple generic and certificate leaf[subject.OU] = "2FNC3A47ZF"' \
    "$package/soloist"; then
    echo "Signature de Spotify non valide. Installation annulée." >&2
    exit 1
fi
mkdir -p "$engine"
# Remplacer le fichier d'un bloc : macOS mémorise la signature de l'ancien.
for name in THIRD_PARTY_LICENSES.txt CHANGELOG.md soloist; do
    cp "$package/$name" "$engine/.$name.neuf"
    mv -f "$engine/.$name.neuf" "$engine/$name"
done
echo "Soloist est prêt. Ouvre Spotilight."
