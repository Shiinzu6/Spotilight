<p align="center"><img src="Logo.png" alt="" width="96" height="96"></p>
<h1 align="center">Spotilight</h1>
<p align="center">Un lecteur Spotify léger et natif pour Mac et Windows, écrit en Rust.</p>
<p align="center"><a href="../../releases/latest"><b>Télécharger</b></a> · <a href="#installer">Installer</a> · <a href="PRIVACY.md#français">Vie privée</a> · <a href="README.md">English</a></p>

<p align="center"><a href="https://github.com/Shiinzu6/Spotilight/blob/media/main-fr.mp4"><img src="https://raw.githubusercontent.com/Shiinzu6/Spotilight/media/main-fr.webp" alt="Panneaux redimensionnés, recherche, couleurs et paroles en plein écran dans Spotilight" width="100%"></a></p>

<p align="center"><sub>Bibliothèque de démonstration : titres, pochettes et paroles sont inventés. Clique sur une vidéo pour la version nette.</sub></p>

- **Le DJ** : lance le DJ de Spotify en un clic, directement dans le lecteur.
- **Les Blends** : tes Blends avec leurs titres, et qui a ajouté quoi. Retrouvés automatiquement grâce à l'app Spotify de l'ordinateur, ou ajoutés avec un lien.
- **Le mini-lecteur** : il reste au-dessus de tes fenêtres, à la taille que tu veux.
- **Les paroles synchronisées**, jusqu'au plein écran.
- **Soie Live** : un ruban qui bouge avec ta musique.
- **Léger** : pas de navigateur web à l'intérieur, environ 180 Mo de mémoire pendant la lecture.

Et aussi : recherche, file d'attente, historique, Spotify Connect, français et anglais.

## Mini-lecteur

<p align="center"><a href="https://github.com/Shiinzu6/Spotilight/blob/media/mini-fr.mp4"><img src="https://raw.githubusercontent.com/Shiinzu6/Spotilight/media/mini-fr.webp" alt="Le mini-lecteur passe du grand format au bandeau, puis se déplace au-dessus d'une autre fenêtre" width="100%"></a></p>

Grande pochette, bandeau ou tout petit : tire un coin et il s'adapte.

## À ton goût

| Lavande | Menthe |
|:---:|:---:|
| ![Pastel lavande](docs/fr/pastel-lavender.webp) | ![Pastel menthe](docs/fr/pastel-mint.webp) |
| **Couleurs de la pochette** | **Classique** |
| ![Couleurs qui suivent la pochette](docs/fr/pastel-cover.webp) | ![Thème Classique](docs/fr/classic.webp) |

Toutes les teintes pastel, un verre réglable, des panneaux redimensionnables.

## Paroles en plein écran

![Paroles synchronisées en plein écran](docs/fr/lyrics.webp)

## Installer

Il te faut **Spotify Premium** et un Mac Apple Silicon (macOS 14.2 ou plus récent) ou un PC 64 bits sous Windows 11.

**Mac** : ouvre [`Spotilight.dmg`](../../releases/latest/download/Spotilight.dmg) et glisse l'app dans Applications. Si macOS la bloque, va dans **Réglages Système → Confidentialité et sécurité → Ouvrir quand même**.

**Windows** : extrais [`Spotilight-Windows.zip`](../../releases/latest/download/Spotilight-Windows.zip) et ouvre `Spotilight.exe`. Si Windows t'avertit, clique sur **Informations complémentaires → Exécuter quand même**.

Ces avertissements s'affichent car l'app n'a pas de signature payante.

### Premier lancement (environ 5 minutes)

1. Clique sur **Installer Soloist**, [le moteur de lecture de Spotify](https://developer.spotify.com/personal/documentation/soloist), et colle ta clé dans la fenêtre qui s'ouvre.
2. Dans Spotify, lance un titre et choisis **Spotilight** dans la liste des appareils.
3. Pour tes likes et tes playlists, crée une application dans le [tableau de bord Spotify](https://developer.spotify.com/dashboard) avec l'adresse de redirection `http://127.0.0.1:8898/callback`, puis colle son **Client ID** dans Spotilight.

Garde ta clé Soloist et ton Client Secret pour toi. Soloist expire après 90 jours : il suffit de le réinstaller.

## Vie privée

Pas de serveur, pas de suivi, pas de publicité. Tes données restent sur ton ordinateur ; l'app parle seulement à Spotify et, pour les paroles, à [LRCLIB](https://lrclib.net). [Détails](PRIVACY.md#français)

## Compiler

Avec [Rust](https://rustup.rs) : `./Creer-App-Mac.sh` sur Mac (`./Creer-App-Windows.sh` y crée aussi la version Windows), ou `cargo build --release` sous Windows. Essaie la démo avec `cargo run --release -- --apercu`.

## Licence

[MIT](LICENSE) pour le code, [d'autres licences libres](assets/glass/LICENSES.txt) pour les icônes.

Projet indépendant, ni créé ni approuvé par Spotify. Spotify et son logo sont des marques de Spotify AB. Lancer un Jam actionne l'app Spotify de l'ordinateur, et les Blends et les likes peuvent être lus dans ses fichiers locaux. Spotify peut restreindre tout cela à tout moment : tu utilises l'app à tes risques.
