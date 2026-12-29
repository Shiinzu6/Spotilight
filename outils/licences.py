"""Rassemble les licences des bibliothèques livrées dans l'app.
Usage : python3 outils/licences.py x86_64-pc-windows-gnullvm sortie.txt [fichier supplémentaire…]"""
import json, pathlib, subprocess, sys

MIT = '''MIT License. Copyright (c) the project's contributors.

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.'''

cible, sortie, *autres = sys.argv[1:]
donnees = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", cible]))
liens = {n["id"]: [d["pkg"] for d in n["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
         for n in donnees["resolve"]["nodes"]}
vus, reste = set(), [donnees["resolve"]["root"]]
while reste:
    i = reste.pop()
    if i not in vus:
        vus.add(i)
        reste += liens[i]
textes = {}
for p in sorted(donnees["packages"], key=lambda p: p["name"]):
    if p["id"] not in vus or p["id"] == donnees["resolve"]["root"]:
        continue
    dossier = pathlib.Path(p["manifest_path"]).parent
    fichiers = sorted(f for f in dossier.iterdir()
                      if f.is_file() and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE")))
    nom = f'{p["name"]} {p["version"]} · {p["license"]}\n{p["repository"] or ""}'
    corps = "\n\n".join(f.read_text(errors="replace").strip() for f in fichiers) or MIT
    textes.setdefault(corps, []).append(nom)
with open(sortie, "w", encoding="utf-8") as f:
    f.write("Third-party software included in Spotilight\n")
    for nom in autres:
        f.write("\n" + "=" * 70 + "\n" + pathlib.Path(nom).read_text(errors="replace").strip() + "\n")
    for corps, noms in textes.items():
        f.write("\n" + "=" * 70 + "\n" + "\n".join(noms) + "\n\n" + corps + "\n")
print(f"{sum(map(len, textes.values()))} bibliothèques : {sortie}")
