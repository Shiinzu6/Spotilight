<p align="center"><img src="Logo.png" alt="" width="96" height="96"></p>
<h1 align="center">Spotilight</h1>
<p align="center">A light, native Spotify player for Mac and Windows, written in Rust.</p>
<p align="center"><a href="../../releases/latest"><b>Download</b></a> · <a href="#install">Install</a> · <a href="PRIVACY.md">Privacy</a> · <a href="README.fr.md">Français</a></p>

![Spotilight with its demo library](docs/player.png)

No web browser inside: the window is drawn directly by the app. Sound comes from [Spotify Soloist](https://developer.spotify.com/personal/documentation/soloist), Spotify's own playback engine.

> Spotilight is an independent project. It is not made, endorsed or supported by Spotify.

## What it does

- **Your library**: liked songs, playlists, albums, artists and search.
- **Playback**: queue, shuffle, repeat, history, audio output and volume normalization.
- **Night Glass**: a translucent window with adjustable opacity, plus pastel colours that can follow the cover.
- **Live Silk**: a ribbon behind the controls that moves with the music.
- **Mini player** that stays on top.
- **Lyrics**: your own LRC files, or synced lyrics from [LRCLIB](https://lrclib.net).
- **Spotify Connect**: send playback to your other devices.
- **English and French**: follows your system language, and you can change it in Preferences.

![Preferences](docs/preferences.png)

## What you need

- A **Spotify Premium** account.
- A Mac with Apple Silicon and macOS 14.2 or later, or a 64-bit PC with Windows 11.
- About five minutes for the first setup. Spotify asks every user to create their own free keys, so the app cannot do this step for you.

## Install

### Mac

1. Download `Spotilight.dmg` from [Releases](../../releases/latest), open it and drag Spotilight to Applications.
2. Open it. macOS blocks it the first time because the app is not notarized by Apple.
3. Go to **System Settings → Privacy & Security**, scroll down and click **Open Anyway**.

### Windows

1. Download `Spotilight-Windows.zip` from [Releases](../../releases/latest), extract it and open `Spotilight.exe`.
2. If Windows shows “Windows protected your PC”, click **More info**, then **Run anyway**. The app is not signed.

`SHA256SUMS.txt` in each release lets you check your download.

### First launch

1. **Sound.** Click **Install Soloist**: it is downloaded from Spotify and its signature is checked. Get your key from Spotify and paste it in the Soloist window that opens. Never share this key.
2. **Pairing.** Open Spotify on the same network, play a song, open the device list and choose **Spotilight**.
3. **Library (optional).** To see your likes and playlists, create an app in the [Spotify dashboard](https://developer.spotify.com/dashboard) with the redirect URI `http://127.0.0.1:8898/callback`, then paste its **Client ID** in Spotilight. Never paste the Client Secret.

Spotify limits how many requests each account can make. When the limit is reached, Spotilight waits and tells you when it will try again.

## Privacy

There is no Spotilight server, no account, no analytics and no advertising. Your data stays on your computer, and the app talks to Spotify and, for lyrics, to LRCLIB. [The full list is here](PRIVACY.md).

## Good to know

- Playback needs Spotify Premium, and Soloist builds expire after 90 days. Install it again when that happens.
- Some features go further than Spotify's public API: starting a Jam operates the Spotify desktop app, and liked songs or Blends can be read from its local files, without changing them. Spotify may change or restrict these at any time, as well as access to its services. You use Spotilight at your own risk.

## Build it yourself

You need [Rust](https://rustup.rs). One codebase serves both systems.

```sh
# Mac: needs the Xcode command line tools
./Creer-App-Mac.sh          # target/Spotilight.app
./Creer-Paquet-Mac.sh       # target/Spotilight.dmg
./Creer-App-Windows.sh      # target/Spotilight-Windows.zip, built from the Mac

# Windows: needs the Visual Studio C++ build tools
cargo build --release
```

`cargo run --release -- --apercu` opens the app with a demo library, without an account. Run the tests with `cargo test`. The code and its comments are in French.

## License

The code is under the [MIT license](LICENSE). Icons come from Lucide, Heroicons and Remix Icon, under [their own licenses](assets/glass/LICENSES.txt).

Spotify and its logo are trademarks of Spotify AB. They only show where the content comes from and are not covered by the MIT license.
