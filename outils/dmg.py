#!/usr/bin/env python3
"""Crée le DMG avec sa fenêtre d'installation : grande icône, flèche, Applications.

    python3 outils/dmg.py <Spotilight.app> <sortie.dmg>

Le Finder lit la mise en page dans un fichier .DS_Store. Il est écrit ici à la
main : aucune fenêtre à ouvrir, donc le même résultat sur ce Mac et sur GitHub.
"""
import os
import plistlib
import shutil
import struct
import subprocess
import sys
import tempfile

NOM = "Spotilight"
FENETRE = (660, 428)  # barre de titre comprise
ICONES = {f"{NOM}.app": (170, 195), "Applications": (490, 195),
          # Rangés hors de la vue, même quand le Finder montre les fichiers cachés.
          ".fond.tiff": (170, 900), ".VolumeIcon.icns": (330, 900), ".DS_Store": (490, 900)}
MAC_1904 = 2082844800


def alias(volume, fichier):
    """Alias (version 2) vers un fichier à la racine du volume."""
    v, f = os.stat(volume), os.stat(os.path.join(volume, fichier))
    ne = lambda s: int(s.st_birthtime) + MAC_1904
    pascal = lambda s, n: struct.pack(f"{n}p", s.encode())
    corps = struct.pack(">h28sI2shI64sII4s4shhI2s10s", 0, pascal(NOM, 28), ne(v), b"H+", 5, 2,
                        pascal(fichier, 64), f.st_ino, ne(f), b"\0" * 4, b"\0" * 4, -1, -1, 0,
                        b"\0" * 2, b"\0" * 10)
    utf16 = lambda s: struct.pack(">H", len(s)) + s.encode("utf-16-be")
    for cle, val in [(0, NOM.encode()), (2, f"{NOM}:{fichier}".encode()), (14, utf16(fichier)),
                     (15, utf16(NOM)), (16, struct.pack(">Q", ne(v) << 16)),
                     (17, struct.pack(">Q", ne(f) << 16)), (18, f"/{fichier}".encode()),
                     (19, f"/Volumes/{NOM}".encode())]:
        corps += struct.pack(">hH", cle, len(val)) + val + b"\0" * (len(val) % 2)
    corps += struct.pack(">hH", -1, 0)
    return struct.pack(">4sHH", b"\0" * 4, len(corps) + 8, 2) + corps


def ds_store(volume):
    blob = lambda b: b"blob" + struct.pack(">I", len(b)) + b
    plist = lambda d: blob(plistlib.dumps(d, fmt=plistlib.FMT_BINARY))
    fiches = [
        (".", b"bwsp", plist({
            "WindowBounds": "{{240, 220}, {%d, %d}}" % FENETRE, "ShowSidebar": False,
            "ContainerShowSidebar": False, "ShowToolbar": False, "ShowStatusBar": False,
            "ShowPathbar": False, "ShowTabView": False, "PreviewPaneVisibility": False,
            "SidebarWidth": 0})),
        (".", b"icvl", b"type" + b"icnv"),
        (".", b"icvp", plist({
            "viewOptionsVersion": 1, "arrangeBy": "none", "iconSize": 128.0, "textSize": 14.0,
            "labelOnBottom": True, "showIconPreview": True, "showItemInfo": False,
            "gridSpacing": 100.0, "gridOffsetX": 0.0, "gridOffsetY": 0.0,
            "scrollPositionX": 0.0, "scrollPositionY": 0.0, "backgroundType": 2,
            "backgroundColorRed": 1.0, "backgroundColorGreen": 1.0, "backgroundColorBlue": 1.0,
            "backgroundImageAlias": alias(volume, ".fond.tiff")})),
        (".", b"vSrn", b"long" + struct.pack(">I", 1)),
    ] + [(nom, b"Iloc", blob(struct.pack(">IIII", x, y, 0xFFFFFFFF, 0xFFFF0000)))
         for nom, (x, y) in ICONES.items()]
    fiches.sort(key=lambda f: (f[0].lower(), f[1]))
    feuille = struct.pack(">II", 0, len(fiches)) + b"".join(
        struct.pack(">I", len(n)) + n.encode("utf-16-be") + code + val for n, code, val in fiches)
    assert len(feuille) <= 4096, "mise en page trop longue pour une seule page"
    # Blocs : 0 la table (2048 à 2048), 1 l'en-tête de l'arbre (32 à 32), 2 la feuille (4096 à 4096).
    table = struct.pack(">II", 3, 0) + struct.pack(">256I", 2048 | 11, 32 | 5, 4096 | 12, *[0] * 253)
    table += struct.pack(">I", 1) + b"\x04DSDB" + struct.pack(">I", 1)
    for n in range(32):
        libre = 5 < n < 31 and n not in (11, 12)
        table += struct.pack(">II", 1, 1 << n) if libre else struct.pack(">I", 0)
    f = bytearray(4 + 8192)
    f[0:4] = struct.pack(">I", 1)
    f[4:36] = struct.pack(">4sIII", b"Bud1", 2048, 2048, 2048) + bytes.fromhex("0000100c000000870000200b00000000")
    f[36:56] = struct.pack(">IIIII", 2, 0, len(fiches), 1, 4096)
    f[4 + 2048:4 + 2048 + len(table)] = table
    f[4 + 4096:4 + 4096 + len(feuille)] = feuille
    return bytes(f)


def lance(*args):
    subprocess.run(args, check=True, stdout=subprocess.DEVNULL)


def main(app, sortie):
    ici = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    with tempfile.TemporaryDirectory(prefix="spotilight.") as tmp:
        source, volume, brut = (os.path.join(tmp, n) for n in ("source", "volume", "brut.dmg"))
        os.mkdir(source)
        os.mkdir(volume)
        lance("ditto", "--norsrc", "--noextattr", app, f"{source}/{NOM}.app")
        lance("codesign", "--verify", "--strict", f"{source}/{NOM}.app")
        os.symlink("/Applications", f"{source}/Applications")
        shutil.copyfile(f"{ici}/mac/fond-dmg.tiff", f"{source}/.fond.tiff")
        shutil.copyfile(f"{ici}/assets/Spotilight.icns", f"{source}/.VolumeIcon.icns")
        # Une image modifiable d'abord : le fond est désigné par son numéro dans le volume.
        lance("hdiutil", "create", "-quiet", "-fs", "HFS+", "-format", "UDRW", "-volname", NOM,
              "-srcfolder", source, brut)
        lance("hdiutil", "attach", "-quiet", "-nobrowse", "-noautoopen", "-mountpoint", volume, brut)
        try:
            with open(f"{volume}/.DS_Store", "wb") as f:
                f.write(ds_store(volume))
            # Le volume porte l'icône de l'app.
            lance("xattr", "-wx", "com.apple.FinderInfo", "00" * 8 + "0400" + "00" * 22, volume)
            shutil.rmtree(f"{volume}/.fseventsd", ignore_errors=True)
        finally:
            lance("hdiutil", "detach", "-quiet", volume)
        lance("hdiutil", "convert", "-quiet", brut, "-ov", "-format", "UDZO", "-o", sortie)
    lance("hdiutil", "verify", "-quiet", sortie)


if __name__ == "__main__":
    main(*sys.argv[1:3])
