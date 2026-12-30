# Jukebox

Jukebox is a Spotify client for [Rex](https://www.superlogical.com/rex): a block that plays, searches and manages your music from a terminal pane.

**Jukebox is not meant to replace Spotify.** It is a terminal-focused alternative for people who live in a terminal. It needs Spotify Premium, and it is not made or endorsed by Spotify. All music, podcasts, audiobooks, covers and information come from Spotify.

It runs on macOS, Linux and Windows, and needs Rex 1.1.0-preview.4 or later. It plays no sound itself: a device does, such as the Spotify app, a tab with [the web player](https://open.spotify.com), a phone, a speaker or Spotify Soloist on this computer.

## Set up

You need Spotify Premium, and your own Spotify app:

1. In [Spotify's dashboard](https://developer.spotify.com/dashboard), create an app for the **Web API**.
2. Add the redirect URI `http://127.0.0.1:8888/callback`.
3. Copy its **Client ID**. The block doesn't use the client secret.

Then, from the top of this repository:

```bash
cargo install --path jukebox
rexkit-jukebox login CLIENT_ID
rexkit-jukebox install
rex config reload
rex block new dev.rexkit.jukebox
```

## Use

| Key | What it does |
| --- | --- |
| `space` | Play or pause |
| `n`, `p` | Next, previous |
| left, right | Back or forward 10 seconds |
| up, down | Volume, on devices that allow it |
| `s`, `x` | Shuffle, repeat |
| `/` | Search for songs, albums, artists and playlists |
| `b` | Your library: liked songs, albums, artists, recent and top, podcasts, audiobooks, playlists |
| `i` | Add the song to a playlist |
| `q` | The queue: what plays next |
| `d` | Devices: choose where it plays |
| `a`, `t` | Album, artist of the song |
| `f` | Save or unsave the song |
| `l` | Lyrics |
| `o` | Open the song on the web |
| `r` | Refresh |

In a list, `enter` plays a song or opens a playlist, album or artist, `p` plays the row, `e` adds a song to the queue, `f` saves or unsaves, follows or unfollows an artist or playlist (press it twice), and `esc` goes back. `i` adds the row to a playlist. In your library, `c` makes a playlist and `m` edits one; `m` also edits the playlist that you are looking at. In a playlist, `x` removes a song (press it twice) and `[` `]` move it. More results load as you reach the bottom. Podcast episodes go on from where you left them. You can also click the buttons, the progress bar, a result and the device's name.

The edit form has the name, description, public or private, and a new cover. `tab`, up and down move between them, `space` changes public or private, `enter` saves and `esc` cancels. Only what you change is saved. A cover is the full path of a JPEG file (`~` and quotes are fine); a large one is made smaller before the upload. A description can't be emptied here. Opened from your library, the form doesn't know the description or who sees the playlist, and keeps them unless you set them.

In a pane 80 columns or wider, the cover is beside the player. On macOS and Linux it is Spotify's own picture, as it is, if Rex can show it: that needs Perl, and is experimental, because Rex's Lua has no public way to show pictures. `install` adds [RexKit](https://github.com/ZBGC/rexkit)'s Lua kit for that, so run `install` again after an update. Otherwise, and always on Windows, the cover is drawn with colored characters. `rexkit-jukebox pictures off` draws it everywhere.

While a pane is open, it asks Spotify what is playing every 10 seconds, or at the end of the song, every 30 seconds when paused and every minute when there is nothing. While Soloist plays, it doesn't ask: one background process listens to Soloist, which needs its local socket (no password, this computer only). Soloist is stopped after 10 minutes without music.

## Play on this computer without the Spotify app

[Spotify Soloist](https://developer.spotify.com/personal/documentation/soloist) is Spotify's own player without a window, for Linux, Apple Silicon Macs and x86_64 Windows. Download it, save your Soloist key with its `setup-api-key` command, and tell the block where it is:

```bash
rexkit-jukebox soloist PATH_TO_SOLOIST
rexkit-jukebox player soloist
```

Or choose it for one pane: `rex block new dev.rexkit.jukebox '{"player":"soloist"}'`. Then playing starts Soloist if it isn't running, and plays on this computer, as a device named Rex. The first time, pick Rex once in a Spotify app. `rexkit-jukebox player app` goes back.

## Lyrics

Lyrics are off. They come from [LRCLIB](https://lrclib.net), which gets the title, artist, album and length of each song whose lyrics you look at. **Spotify's [Developer Policy](https://developer.spotify.com/personal/documentation/policy) (III.5) doesn't allow lyrics from another service, so Spotify may end your app's access.** To turn them on anyway: `rexkit-jukebox lyrics on`.

## What it saves

The tokens are in `tokens.json`, in `%APPDATA%\rexkit-jukebox` on Windows and `~/.config/rexkit-jukebox` elsewhere. The list on screen is kept there too. Anyone who can read it can control your playback. `rexkit-jukebox logout` deletes it. Spotify ends a login after 6 months; then log in again. Uploading a cover needs the `ugc-image-upload` permission: if you logged in before the edit form had a cover, run `rexkit-jukebox login CLIENT_ID` once more.
