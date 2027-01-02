# Jukebox

[![CI](https://github.com/jadendc/jukebox/actions/workflows/ci.yml/badge.svg)](https://github.com/jadendc/jukebox/actions/workflows/ci.yml)
![Line coverage: at least 90%](https://img.shields.io/badge/line%20coverage-%E2%89%A590%25-brightgreen)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

Jukebox is a Spotify client in a terminal pane: play, search and manage your music without leaving your terminal.

![Jukebox in a Rex pane, in use](docs/media/demo.webp)

**Jukebox is not meant to replace Spotify.** It is a terminal-focused alternative, and it is not made or endorsed by Spotify. All music, podcasts, audiobooks, covers and information about them come from Spotify. Jukebox decodes no sound itself: the Spotify app, a phone, a speaker or another device plays it, or Spotify's own [Soloist](docs/guide.md#play-on-this-computer-with-soloist) on this computer.

## What it looks like

<p>
  <img src="docs/media/artist.png" width="32%" alt="An artist's page, with their photo, name and releases">
  <img src="docs/media/album.png" width="32%" alt="An album, its songs numbered under its cover and name">
  <img src="docs/media/search.png" width="32%" alt="Search results, the best match first">
</p>
<p>
  <img src="docs/media/menu.png" width="32%" alt="The menu a right click opens on a song">
  <img src="docs/media/queue.png" width="32%" alt="The queue, with the library at one side and what plays and its lyrics at the other">
  <img src="docs/media/song.png" width="32%" alt="A song's page, with its cover and credits">
</p>
<p>
  <img src="docs/media/about.png" width="32%" alt="An artist's biography and facts">
  <img src="docs/media/settings.png" width="32%" alt="The settings, in cards with switches">
  <img src="docs/media/help.png" width="32%" alt="The help page, the keys on cards by what they are for">
</p>

**The pane takes the color of the cover**, and fades to the next one when the song changes. Turn it on in the settings, under Looks: "Fading background", and "Color from cover" for the accent.

**Lyrics** fill the pane in a deep shade of the cover, the current line in white. They are off until you turn them on under [Unofficial features](#unofficial-features).

![Lyrics of two songs, each on the color of its cover, the line being sung in white](docs/media/lyrics.png)

**Themes** repaint the whole pane: Spotify, Nord, Dracula, Gruvbox, Midnight (pure black), Catppuccin Mocha, Tokyo Night, Rosé Pine, Everforest, deep ocean, synthwave, vinyl, matrix and a light sakura one, a light paper one, or amber.

**Any pane size.** It drops what does not fit, down to a few lines.

The pictures are screenshots of Jukebox in the spotify-like layout. Playlists and liked marks are painted out, and lyrics are blurred except in the public-domain song.

## Why use it

- **A fraction of the memory.** In a Rex that is already open, playing a song with Jukebox took 70 MB, including its audio player (Soloist) and what Rex needs to draw it, and 97 MB with lyrics. The Spotify desktop app took about 590 MB.
- **Beside your work.** It is a pane in your terminal, down to a two-row mini player, so there is no window to switch to.
- **Keys for everything**, and the mouse where you want it.
- **A familiar look:** your library, the view and a now-playing panel with credits and the artist.
- **Open source**, and outside services such as Wikipedia and lyrics stay off until you turn them on.

![Without lyrics, Jukebox used 70 MB and the Spotify app 591 MB, both at 0.11% CPU on Task Manager's scale. With lyrics, Jukebox used 97 MB and the Spotify app 591 MB, both at 0.12%](docs/media/resources.png)

| While playing | Memory | CPU, as Task Manager counts | CPU, of one core |
| --- | --- | --- | --- |
| **Without lyrics** | | | |
| Jukebox, in a Rex that is already open | 70 MB | 0.11% | 1.70% |
| Jukebox, counting all of Rex | 193 MB | 0.12% | 1.98% |
| Spotify desktop app | 591 MB | 0.11% | 1.75% |
| **With lyrics** | | | |
| Jukebox, in a Rex that is already open | 97 MB | 0.12% | 1.90% |
| Jukebox, counting all of Rex | 223 MB | 0.14% | 2.16% |
| Spotify desktop app | 591 MB | 0.12% | 1.87% |

In a Rex you already use, Jukebox takes about a seventh of the memory without lyrics and a sixth with them, with about the same CPU without lyrics and less with them. If you open Rex only for Jukebox, it takes about a third of the memory, and more CPU than the Spotify app without lyrics. The CPU figures are all small on this 16-thread processor. [How this was measured](docs/guide.md#resource-use).

The Spotify app remains the choice for [what third-party apps can't do](docs/guide.md#not-possible).

## Features

- **Play and browse:** your library, playlists, albums, artists, podcasts and audiobooks, with a sidebar, Home and a now-playing panel.
- **Search** with Spotify's best match first, and pasted links.
- **Manage:** like, follow, queue, and make and edit playlists.
- **Devices:** control any Spotify device, or play on this computer with Soloist, choosing its output, exclusive mode, loudness and cache.
- **Queue:** while Soloist plays, your queue and autoplay are marked apart.
- **True shuffle** (off at first): the shuffle button of a list picks a uniformly random order.
- **Made for the mouse:** a left click plays or opens, and a right click opens a menu where the pointer is.
- A sleep timer, a mini player, themes and key hints if you want them.

## Unofficial features

> **Jukebox does not endorse, support or back these features.** Spotify's [Developer Terms](https://developer.spotify.com/terms) and [Developer Policy](https://developer.spotify.com/policy) may not allow them, so each is off unless you turn it on. Turning one on is your own choice, at your own risk: Spotify may end your app's access. **Any of them will be removed if Spotify asks.** Jukebox is not affiliated with or endorsed by Spotify.

Turn them on in the settings (`,`), under **Unofficial**:

- Spotify's DJ, from the sidebar, the bottom bar or `D`.
- Saved stations: links to mixes, the daylist and radio.
- Lyrics from LRCLIB.
- A listening history kept on this computer, with a recap.
- Last.fm scrobbling.
- Credits and biographies from MusicBrainz and Wikipedia.
- A Discord status and now-playing files.

## Rex and RexKit

[Superlogical Rex](https://www.superlogical.com/rex) is a new terminal, with sessions that keep running and can be reached from other devices. A block is a pane in Rex that isn't a terminal, and Jukebox is one.

[RexKit](https://github.com/ZBGC/rexkit) is a framework for Rex blocks, made by the community, not by Superlogical. Jukebox is written in Rust with its `rexkit-block` crate, and uses its Lua kit to show covers as real pictures (experimental).

## You need

- Spotify Premium.
- Your own Spotify developer app.
- Rex 1.1.0-preview.4 or later, on macOS, Linux or Windows.
- Rust 1.88 or later. On Linux also the OpenSSL development files and `pkg-config`.

## Quick start

1. In [Spotify's dashboard](https://developer.spotify.com/dashboard), create an app for the **Web API**.
2. Add the redirect URI `http://127.0.0.1:8888/callback`, exactly so.
3. Copy its **Client ID** (not the client secret), then run:

```bash
cargo install --locked --git https://github.com/jadendc/jukebox
rexkit-jukebox setup
rex block new dev.rexkit.jukebox.player
```

`setup` asks for the Client ID, logs you in and installs the block.

## Run it

In a Rex terminal, start a song on any Spotify device, then open Jukebox beside your shell:

```bash
rex block new dev.rexkit.jukebox.player
```

Or choose where it goes, and how much room it gets:

```bash
rex block new dev.rexkit.jukebox.player --split below --ratio 30
```

In the pane, `space` plays or pauses, `/` searches, `q` shows what plays next and `?` lists every key. A pane under 9 rows or 28 columns is a mini player.

## More

- [Guide](docs/guide.md): keys, features, settings, covers, Soloist, lyrics, updating and what is saved.
- [Contributing](CONTRIBUTING.md)
- [MIT license](LICENSE)
