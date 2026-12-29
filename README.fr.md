<p align="center"><img src="Logo.png" alt="" width="96" height="96"></p>
<h1 align="center">Spotilight</h1>
<p align="center">Un lecteur Spotify léger et natif pour Mac et Windows, écrit en Rust.</p>
<p align="center"><a href="../../releases/latest"><b>Télécharger</b></a> · <a href="#installer">Installer</a> · <a href="PRIVACY.md#français">Vie privée</a> · <a href="README.md">English</a></p>

![Spotilight avec sa bibliothèque de démonstration](docs/lecteur.png)

Aucun navigateur web à l'intérieur : la fenêtre est dessinée directement par l'app. Le son vient de [Spotify Soloist](https://developer.spotify.com/personal/documentation/soloist), le moteur de lecture de Spotify.

> Spotilight est un projet indépendant. Il n'est ni créé, ni approuvé, ni pris en charge par Spotify.

## Ce que fait l'app

- **Ta bibliothèque** : titres likés, playlists, albums, artistes et recherche.
- **La lecture** : file d'attente, lecture aléatoire, répétition, historique, sortie audio et normalisation du volume.
- **Glass Nuit** : une fenêtre translucide à l'opacité réglable, avec des couleurs pastel qui peuvent suivre la pochette.
- **Soie Live** : un ruban derrière les commandes, qui bouge avec la musique.
- **Un mini-lecteur** qui reste au premier plan.
- **Les paroles** : tes fichiers LRC, ou les paroles synchronisées de [LRCLIB](https://lrclib.net).
- **Spotify Connect** : envoie la lecture vers tes autres appareils.
- **Français et anglais** : l'app suit la langue du système, modifiable dans les Préférences.

![Préférences](docs/preferences-fr.png)

## Ce qu'il te faut

- Un compte **Spotify Premium**.
- Un Mac Apple Silicon sous macOS 14.2 ou plus récent, ou un PC 64 bits sous Windows 11.
- Environ cinq minutes pour la première configuration. Spotify demande à chacun de créer ses propres clés gratuites, l'app ne peut pas le faire à ta place.

## Installer

### Mac

1. Télécharge `Spotilight.dmg` dans les [Releases](../../releases/latest), ouvre-le et glisse Spotilight dans Applications.
2. Ouvre l'app. macOS la bloque la première fois, car elle n'est pas validée par Apple.
3. Va dans **Réglages Système → Confidentialité et sécurité**, descends et clique sur **Ouvrir quand même**.

### Windows

1. Télécharge `Spotilight-Windows.zip` dans les [Releases](../../releases/latest), extrais-le et ouvre `Spotilight.exe`.
2. Si « Windows a protégé votre ordinateur » s'affiche, clique sur **Informations complémentaires**, puis **Exécuter quand même**. L'app n'est pas signée.

Le fichier `SHA256SUMS.txt` de chaque version permet de vérifier le téléchargement.

### Premier lancement

1. **Le son.** Clique sur **Installer Soloist** : il est téléchargé chez Spotify et sa signature est vérifiée. Récupère ta clé chez Spotify et colle-la dans la fenêtre de Soloist qui s'ouvre. Ne la donne à personne.
2. **L'association.** Ouvre Spotify sur le même réseau, lance un titre, ouvre la liste des appareils et choisis **Spotilight**.
3. **La bibliothèque (facultatif).** Pour voir tes likes et tes playlists, crée une application dans le [tableau de bord Spotify](https://developer.spotify.com/dashboard) avec l'adresse de redirection `http://127.0.0.1:8898/callback`, puis colle son **Client ID** dans Spotilight. Ne colle jamais le Client Secret.

Spotify limite le nombre de requêtes par compte. Quand la limite est atteinte, Spotilight attend et t'indique quand il réessaiera.

## Vie privée

Pas de serveur Spotilight, pas de compte à créer, pas de statistiques ni de publicité. Tes données restent sur ton ordinateur, et l'app parle à Spotify et, pour les paroles, à LRCLIB. [La liste complète est ici](PRIVACY.md#français).

## Bon à savoir

- La lecture demande Spotify Premium, et chaque version de Soloist expire après 90 jours. Il suffit alors de le réinstaller.
- Certaines fonctions vont plus loin que l'API publique de Spotify : lancer un Jam actionne l'app Spotify de l'ordinateur, et les titres likés ou les Blends peuvent être lus dans ses fichiers locaux, sans les modifier. Spotify peut les changer ou les restreindre à tout moment, comme l'accès à ses services. Tu utilises Spotilight à tes risques.

## Compiler l'app

Il faut [Rust](https://rustup.rs). Un seul code sert aux deux systèmes.

```sh
# Mac : avec les outils en ligne de commande Xcode
./Creer-App-Mac.sh          # target/Spotilight.app
./Creer-Paquet-Mac.sh       # target/Spotilight.dmg
./Creer-App-Windows.sh      # target/Spotilight-Windows.zip, depuis le Mac

# Windows : avec les outils C++ de Visual Studio
cargo build --release
```

`cargo run --release -- --apercu` ouvre l'app avec une bibliothèque de démonstration, sans compte. Lance les tests avec `cargo test`.

## Licence

Le code est sous [licence MIT](LICENSE). Les icônes viennent de Lucide, Heroicons et Remix Icon, sous [leurs propres licences](assets/glass/LICENSES.txt).

Spotify et son logo sont des marques de Spotify AB. Ils indiquent seulement d'où vient le contenu et ne sont pas couverts par la licence MIT.
