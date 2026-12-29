#!/bin/sh
# Calcule l'icône en verre par lancer de rayons (verre.rs, à côté de ce script).
# Usage : sh Creer-Icones-Verre.sh lecture|s|soie|lecture-nuit|s-violet|vague-noir|disque dossier-de-sortie
# Produit Spotilight.icns, Spotilight.ico, Logo.png et Apercu.png (1024 px).
set -eu
name=${1:-}
out=${2:-}
case $name in lecture|s|soie|lecture-nuit|s-violet|vague-noir|disque) ;; *) name= ;; esac
if [ -z "$name" ] || [ -z "$out" ]; then
    echo "Usage : sh Creer-Icones-Verre.sh lecture|s|soie|lecture-nuit|s-violet|vague-noir|disque dossier-de-sortie" >&2
    exit 1
fi
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$out"
out=$(cd "$out" && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/icones.XXXXXX")
trap 'rm -rf "$work"' EXIT
sdk=/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk
[ -n "${SDKROOT:-}" ] || [ ! -d "$sdk" ] || export SDKROOT="$sdk"
rustc --edition 2021 -O "$here/verre.rs" -o "$work/verre"

# Icône Mac : chaque taille est calculée, jamais réduite.
mkdir "$work/i.iconset" "$work/ico"
for n in 16 32 64 128 256 512 1024; do
    "$work/verre" "$name" "$n" "$work/$n.png"
done
# Sans la marge ni le liseré du Mac, pour l'en-tête de l'app et Windows.
for n in 16 24 32 48 64 128 256; do
    "$work/verre" "$name" "$n" "$work/ico/$n.png" logo
done
# L'app affiche son logo à 30 points : prendre le dessin prévu pour 64 pixels.
"$work/verre" "$name" 256 "$work/ico/logo.png" logo vue=64
# Le moteur écrit des PNG non compressés, sans profil : les compresser et noter sRGB.
python3 - "$work"/*.png "$work"/ico/*.png <<'PY'
import struct, sys, zlib
def chunk(k, d): return struct.pack(">I", len(d)) + k + d + struct.pack(">I", zlib.crc32(k + d))
def paeth(a, b, c):
    p = a + b - c; x, y, z = abs(p - a), abs(p - b), abs(p - c)
    return a if x <= y and x <= z else b if y <= z else c
for name in sys.argv[1:]:
    d = open(name, "rb").read()
    head, at, data = None, 8, b""
    while at < len(d):
        n, k = struct.unpack(">I4s", d[at:at + 8]); body = d[at + 8:at + 8 + n]; at += 12 + n
        if k == b"IHDR": head = body
        if k == b"IDAT": data += body
    w, h = struct.unpack(">II", head[:8]); raw = zlib.decompress(data); s = w * 4
    out, up = bytearray(), bytes(s)
    for y in range(h):
        row = raw[y * (s + 1) + 1:(y + 1) * (s + 1)]
        out.append(4)
        out += bytes((row[i] - paeth(row[i - 4] if i > 3 else 0, up[i], up[i - 4] if i > 3 else 0)) & 255 for i in range(s))
        up = row
    open(name, "wb").write(d[:8] + chunk(b"IHDR", head) + chunk(b"sRGB", b"\0") + chunk(b"IDAT", zlib.compress(bytes(out), 9)) + chunk(b"IEND", b""))
PY
for n in 16 32 128 256 512; do
    cp "$work/$n.png" "$work/i.iconset/icon_${n}x$n.png"
    cp "$work/$((n * 2)).png" "$work/i.iconset/icon_${n}x$n@2x.png"
done
iconutil -c icns "$work/i.iconset" -o "$out/Spotilight.icns"
cp "$work/ico/logo.png" "$out/Logo.png"
cp "$work/1024.png" "$out/Apercu.png"
python3 - "$work/ico" "$out/Spotilight.ico" <<'PY'
import struct, sys
sizes = [16, 24, 32, 48, 64, 128, 256]
images = [open(f"{sys.argv[1]}/{n}.png", "rb").read() for n in sizes]
at = 6 + 16 * len(sizes)
head = struct.pack("<HHH", 0, 1, len(sizes))
for n, data in zip(sizes, images):
    head += struct.pack("<BBBBHHII", n % 256, n % 256, 0, 0, 1, 32, len(data), at)
    at += len(data)
open(sys.argv[2], "wb").write(head + b"".join(images))
PY
