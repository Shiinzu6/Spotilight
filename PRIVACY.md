# Privacy

[Français](#français)

Spotilight has no server. Its author receives nothing: no account, no analytics, no crash reports, no advertising.

## What stays on your computer

Everything is in `~/Library/Application Support/Sillage` on Mac and `%LOCALAPPDATA%\Sillage` on Windows (Sillage is the app's former name).

| Data | Where |
|---|---|
| Spotify sign-in for your library | macOS Keychain, or a file encrypted by Windows for your account |
| Soloist key and session, audio cache | `data` and `cache`, managed by Soloist. The key you paste goes straight to Soloist: Spotilight keeps no copy |
| Titles, artists and cover links of your likes, opened playlists and searches | `likes.sqlite3` |
| Covers, up to 100 MB | `pochettes` |
| Blends and profile picture | `blends.json`, `avatar.json` |
| Lyrics you add yourself | `paroles` |
| Preferences, shortcuts, library order | `.json` files |

## Who the app talks to

| Service | Why | What is sent |
|---|---|---|
| Spotify (`accounts.spotify.com`, `api.spotify.com`) | Sign-in, library, search, Connect | Your Client ID, your session and your actions |
| Spotify image servers (`scdn.co`, `spotifycdn.com`) | Covers | The image address |
| Spotify Soloist | Playback and download of the engine | Managed by Spotify under its own terms |
| LRCLIB (`lrclib.net`) | Lyrics, only when lyrics are visible and you have no local file | Title, artist, album and duration of the song. No Spotify identifier |
| GitHub (`api.github.com`, `github.com`, `githubusercontent.com`) | Checking for a new version at startup, then once an hour, downloading it only when you click. Can be turned off in Preferences → **Check for updates** | The app version, in the technical header. No personal data |
| Your local network | Finding Google Cast speakers when Connect is open | A standard discovery request |

Like any website, these services see your IP address.

## Access on your computer

- **Spotify desktop files**: read to find Blends, your liked songs when Spotify limits requests, and the Spotify Mix font if you choose it. Never changed, never sent. The liked songs part can be turned off in Preferences.
- **System audio on Mac**: only Soloist's sound, to move Live Silk. Nothing is recorded.
- **Accessibility on Mac**: only if you start a Jam from Spotilight, to press the button in Spotify.

## Disconnect and delete

**Profile → Disconnect library** removes the Spotify session, likes, playlists, searches and Blends stored by the app. You can also remove the app's access on [your Spotify account page](https://www.spotify.com/account/apps/). To delete everything, including the Soloist key, quit Spotilight and delete the folder above.

---

# Français

Spotilight n'a pas de serveur. Son auteur ne reçoit rien : pas de compte, pas de statistiques, pas de rapport d'erreur, pas de publicité.

## Ce qui reste sur ton ordinateur

Tout est dans `~/Library/Application Support/Sillage` sur Mac et `%LOCALAPPDATA%\Sillage` sous Windows (Sillage est l'ancien nom de l'app).

| Données | Emplacement |
|---|---|
| Connexion Spotify pour ta bibliothèque | Trousseau de macOS, ou fichier chiffré par Windows pour ton compte |
| Clé et session Soloist, cache audio | `data` et `cache`, gérés par Soloist. La clé que tu colles va directement à Soloist : Spotilight n'en garde aucune copie |
| Titres, artistes et liens de pochettes de tes likes, playlists ouvertes et recherches | `likes.sqlite3` |
| Pochettes, 100 Mo au maximum | `pochettes` |
| Blends et photo de profil | `blends.json`, `avatar.json` |
| Paroles que tu ajoutes | `paroles` |
| Préférences, raccourcis, ordre de la bibliothèque | fichiers `.json` |

## À qui l'app parle

| Service | Pourquoi | Ce qui est envoyé |
|---|---|---|
| Spotify (`accounts.spotify.com`, `api.spotify.com`) | Connexion, bibliothèque, recherche, Connect | Ton Client ID, ta session et tes actions |
| Serveurs d'images de Spotify (`scdn.co`, `spotifycdn.com`) | Pochettes | L'adresse de l'image |
| Spotify Soloist | Lecture et téléchargement du moteur | Géré par Spotify selon ses conditions |
| LRCLIB (`lrclib.net`) | Paroles, seulement si elles sont affichées et sans fichier local | Titre, artiste, album et durée. Aucun identifiant Spotify |
| GitHub (`api.github.com`, `github.com`, `githubusercontent.com`) | Chercher une nouvelle version au démarrage, puis une fois par heure, la télécharger seulement si tu cliques. Désactivable dans Préférences → **Vérifier les mises à jour** | La version de l'app, dans l'en-tête technique. Aucune donnée personnelle |
| Ton réseau local | Trouver les enceintes Google Cast quand Connect est ouvert | Une requête de découverte standard |

Comme tout site web, ces services voient ton adresse IP.

## Accès sur ton ordinateur

- **Fichiers de l'app Spotify** : lus pour retrouver les Blends, tes titres likés quand Spotify limite les requêtes, et la police Spotify Mix si tu la choisis. Jamais modifiés, jamais envoyés. La partie titres likés se coupe dans les Préférences.
- **Son du système sur Mac** : seulement celui de Soloist, pour animer Soie Live. Rien n'est enregistré.
- **Accessibilité sur Mac** : seulement si tu lances un Jam depuis Spotilight, pour actionner le bouton dans Spotify.

## Se déconnecter et tout effacer

**Profil → Déconnecter la bibliothèque** retire la session Spotify, les likes, playlists, recherches et Blends gardés par l'app. Tu peux aussi retirer l'accès sur [la page de ton compte Spotify](https://www.spotify.com/account/apps/). Pour tout effacer, clé Soloist comprise, quitte Spotilight et supprime le dossier ci-dessus.
