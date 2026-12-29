<p align="center"><img src="Logo.png" alt="" width="96" height="96"></p>
<h1 align="center">Spotilight</h1>
<p align="center">A light, native Spotify player for Mac and Windows, written in Rust.</p>
<p align="center"><a href="../../releases/latest"><b>Download</b></a> · <a href="#install">Install</a> · <a href="PRIVACY.md">Privacy</a></p>

<p align="center"><a href="https://github.com/Shiinzu6/Spotilight/raw/media/main-en.mp4"><img src="https://raw.githubusercontent.com/Shiinzu6/Spotilight/media/main-en.webp" alt="Resizing the panels, searching, changing colours and opening full-screen lyrics in Spotilight" width="100%"></a></p>

<p align="center"><sub>Demo library: songs, covers and lyrics are invented. Click a video to download it in higher quality.</sub></p>

- **DJ**: start Spotify's DJ in one click, right in the player.
- **Blends**: your Blends with their songs, and who added what. Found automatically from the Spotify desktop app, or added with a link.
- **Mini player**: stays on top of your windows, from a tiny strip to a big cover.
- **Playlists**: add a liked song to several playlists at once, or create one, without leaving the player.
- **Synced lyrics**, up to full screen.
- **Live Silk**: a ribbon that moves with your music.
- **Light**: no web browser inside, about 180 MB of memory while playing.

Also: search, queue, history, Spotify Connect, English and French.

## Mini player

<p align="center"><a href="https://github.com/Shiinzu6/Spotilight/raw/media/mini-en.mp4"><img src="https://raw.githubusercontent.com/Shiinzu6/Spotilight/media/mini-en.webp" alt="The mini player going from large to a thin banner, then moving over another window" width="100%"></a></p>

Big cover, slim banner or tiny: drag an edge and it adapts. The wider it gets, the more buttons it shows.

## Make it yours

| Classic | Classic with pastel |
|:---:|:---:|
| ![Classic theme](docs/en/classic.webp) | ![Classic theme with a lavender pastel](docs/en/classic-pastel.webp) |
| **Night Glass** | **Night Glass with pastel** |
| ![Night Glass theme](docs/en/glass.webp) | ![Night Glass with a lavender pastel](docs/en/pastel-lavender.webp) |
| **Mint** | **Colours from the cover** |
| ![Mint pastel](docs/en/pastel-mint.webp) | ![Colours that follow the cover](docs/en/pastel-cover.webp) |

Any pastel hue, adjustable glass, resizable panels.

## Full-screen lyrics

![Full-screen synced lyrics](docs/en/lyrics.webp)

## Install

You need **Spotify Premium** and a Mac with Apple Silicon (macOS 14.2+) or a 64-bit PC with Windows 11.

**Mac**: open [`Spotilight.dmg`](../../releases/latest/download/Spotilight.dmg) and drag the app to Applications. If macOS blocks it, go to **System Settings → Privacy & Security → Open Anyway**.

**Windows**: extract [`Spotilight-Windows.zip`](../../releases/latest/download/Spotilight-Windows.zip) and open `Spotilight.exe`. If Windows warns you, click **More info → Run anyway**.

The warnings appear because the app has no paid signature.

**Updates**: when a new version is out, one click in the app installs it; nothing is installed without you. Version 0.13.2 and older must be updated by hand one last time.

### First launch (about 5 minutes)

1. Click **Install Soloist**, [Spotify's playback engine](https://developer.spotify.com/personal/documentation/soloist), get your key, then paste it in Spotilight.
2. In Spotify, play a song and choose **Spotilight** in the device list.
3. For your likes and playlists, create an app in the [Spotify dashboard](https://developer.spotify.com/dashboard) with the redirect URI `http://127.0.0.1:8898/callback`, then paste its **Client ID** in Spotilight.

Keep your Soloist key and Client Secret to yourself. Soloist expires after 90 days: just install it again.

## Privacy

No server, no tracking, no ads. Your data stays on your computer; the app only talks to Spotify, [LRCLIB](https://lrclib.net) for lyrics and GitHub for updates. [Details](PRIVACY.md)

## Build

With [Rust](https://rustup.rs): `./Creer-App-Mac.sh` on Mac (`./Creer-App-Windows.sh` builds the Windows version from the Mac), or `cargo build --release` on Windows. Try the demo with `cargo run --release -- --apercu`.

## License

[MIT](LICENSE) for the code, [other licenses](assets/glass/LICENSES.txt) for the icons.

Independent project, not made or endorsed by Spotify. Spotify and its logo are trademarks of Spotify AB. Starting a Jam operates the Spotify desktop app, and Blends and likes can be read from its local files. Spotify may restrict this at any time: use it at your own risk.
