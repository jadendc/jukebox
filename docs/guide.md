# Jukebox guide

Everything about setting up and using Jukebox. For the short version, see the [README](../README.md).

Jukebox plays no sound itself. A device does, such as the Spotify app, a tab with [the web player](https://open.spotify.com), a phone, a speaker, or Spotify Soloist on this computer.

## Contents

- [Set up](#set-up) and [update](#update)
- [Keys](#keys), [screens and the bar](#screens-and-the-bar)
- [Features](#features), [actions](#actions), [long lists](#long-lists)
- [Explicit songs](#explicit-songs), [about a song or an artist](#about-a-song-or-an-artist)
- [Settings](#settings), [unofficial features](#unofficial-features), [covers](#covers)
- [Soloist](#play-on-this-computer-with-soloist), [lyrics](#lyrics), [sharing](#sharing-what-plays)
- [Not possible](#not-possible), [how often it asks Spotify](#how-often-it-asks-spotify), [what it saves](#what-it-saves), [resource use](#resource-use)

## Set up

You need:

- Spotify Premium.
- Your own Spotify developer app (see below).
- Rex 1.1.0-preview.4 or later, on macOS, Linux or Windows.
- Rust 1.88 or later, to build. On Linux also the OpenSSL development files and `pkg-config`.

Create the Spotify app:

1. In [Spotify's dashboard](https://developer.spotify.com/dashboard), create an app for the **Web API**.
2. Add the redirect URI `http://127.0.0.1:8888/callback`, exactly so.
3. Copy its **Client ID**. Jukebox doesn't use the client secret.

Then, in a terminal. The commands are the same on macOS, Linux and Windows:

```bash
cargo install --locked --git https://github.com/jadendc/jukebox
rexkit-jukebox setup
rex block new dev.rexkit.jukebox.player
```

`setup` asks for the Client ID, logs you in, installs the block, reloads Rex and offers to set up Soloist (enter skips it). `rexkit-jukebox login CLIENT_ID` and `rexkit-jukebox install` do those steps alone.

Logging in opens your browser and waits up to 5 minutes for the answer, on port 8888.

`rexkit-jukebox doctor` says what is set up (login, Soloist and its key, Rex) and what to do about the rest. It also lists the latest requests that Spotify limited (see [how often it asks Spotify](#how-often-it-asks-spotify)). It prints no secrets. A new pane starts with a short tour; `esc` skips it.

While nothing plays, the player offers to resume the last song, pick a device or open Liked Songs: choose with up, down and `enter`, or click.

### Update

Get the new code, then:

```bash
cargo install --locked --git https://github.com/jadendc/jukebox
rexkit-jukebox install
rex config reload
```

Run `rexkit-jukebox install` after every update, because it writes the block's files for Rex. If you logged in before Jukebox could upload playlist covers, also run `rexkit-jukebox login CLIENT_ID` again.

## Keys

`?` shows the keys in the block.

### Player

| Key | What it does |
| --- | --- |
| `space` | Play or pause |
| `n`, `p` | Next, previous |
| left, right | Seek 10 seconds, or 15 in episodes and chapters |
| up, down, `+`, `-` | Volume, on devices that allow it |
| `s`, `x` | Shuffle, repeat |
| `/` | Search |
| `b` | Your library |
| `q` | The queue: what plays next |
| `d` | Devices: choose where it plays |
| `a`, `t` | Album, first artist of the song |
| `f` | Save the song, or remove it from your library |
| `i` | Add the song to a playlist |
| `o` | Open in the Spotify app, or on the web |
| `y` | Copy the link |
| `Y` | Copy "Artist - Song" and the link |
| `z` | Sleep timer: off, 15, 30, 45, 60 minutes, end of the song, end of the album |
| `0` to `9` | Seek to 0% to 90% of the song. Also in lists and on pages, but not while typing or in the settings |
| `U` | Back to what played before, at the spot where you left it (also in the actions menu) |
| `l` | Lyrics, over any screen |
| `h` | History |
| `u` | Back to the playlist, album or Liked Songs that plays, scrolled as you left it, or else at the song (also `‹ Back to …` above the queue) |
| `,` | Settings |
| `g`, `w` | About the song, about the artist |
| `H` | Home (Spotify-like and Compact layouts) |
| `B`, `N` | Hide or show the sidebar, the panel of what is playing |
| `r` | Refresh |

You can also click the buttons (lyrics among them), shuffle and repeat, the progress bar and the device's name. On the progress bar, here and in the bar, you can also drag: the song moves once, where you let go.

On the volume slider, `♪ ━━━━━●───── − 60% +`, click or drag to set the volume and turn the wheel over it to step by 5%, as the keys do. A narrow pane shows only the number, and a device without a volume shows neither.

### Lists

In the Spotify-like and Compact layouts, a click selects a song and a double click plays it. Drag a song to move it within a playlist, and click with the right button for a menu.

| Key | What it does |
| --- | --- |
| `enter` | Play a song, or open a playlist, album, artist and so on |
| `esc` | Go back |
| up, down, `j`, `k`, PgUp, PgDn, Home, End | Move |
| `p` | Play the row |
| `e` | Add the song or episode to the queue |
| `f` | Save or remove. For an artist or playlist, follow or unfollow (press twice). Unfollowing your own playlist deletes it |
| `i` | Add the song or episode to a playlist |
| `a`, `t` | Album, first artist of the row |
| `o`, `y` | Open in Spotify, copy the link |
| `s`, `S` | Sort by title, artist, time, year or date added; reverse |
| `space`, click at the left of a row | Pick songs: then `e` queues them (up to 20), `i` adds them to a playlist (up to 100), `esc` lets them go |
| `v` | Filter: `enter` keeps it, `esc` clears it |
| `/` | New search |
| left, right | Type of search result |
| left, right | In your library: all, playlists, albums, artists |
| up | From the top of your library: recently played |
| `'` and a letter | Jump to the next row that starts with it |
| `c`, `m` | In your library: new playlist, edit playlist. `m` also edits the open playlist |
| `x` | In a playlist: remove the song (press twice). Every copy of it goes |
| `[`, `]` | In a playlist: move the song up or down, when it isn't sorted or filtered |
| `z` | Sleep timer |
| `r` | Try again, when a list failed to load (or click the message) |
| `P` | In your library: pin the playlist to the top, or unpin it |
| down, `x` | On the empty Search screen: go to the recent searches, forget the selected one |

`n` and the other playback keys work in the player, not in lists, where `space` picks songs. Go back with `esc` to use them.

Pressing the same again while it is under way, or within two seconds, does nothing: a burst of clicks starts a song once. A different song picked meanwhile wins.

## Screens and the bar

The default look is the Spotify layout with the Spotify theme. It puts the library, the view and what is playing on separate dark panels, with a bar over them: `‹` `›`, Home, what is playing, the search box, `?` and `⚙`. Home shows rows of covers, with chips to show one kind; albums and playlists are headed by a large cover beside their name; the queue and recently played share a pair of buttons at the top of their lists.

In a pane of at least 116 columns and 24 rows that shows pictures, both bars are taller: the buttons are round, with drawn icons (on the bottom bar also for lyrics, queue and devices), the cover is larger, and a button Spotify doesn't allow just then is greyed. There the bottom bar stays while nothing plays, and the panel of what is playing is folded until something does.

Smaller panes, and "Words on buttons" or "Plain symbols", keep the bars in characters. The names of albums, playlists, artists and songs head their pages in large letters, drawn with a bold font of your system. An album lists its songs by number, under who it is by, its year and its length, with round buttons to play or shuffle it. The panel of what is playing has, over the cover, what the music plays from and the album's name; a click on either opens it. The panel scrolls with the wheel under those names. `›` beside them, or `N`, collapses it to a strip that opens it again.

The library's sidebar shows from 110 columns (covers only from 80) and the panel from 150. As the pane narrows, the panel goes first, then the library shrinks to its covers. `‹` or `›` at the sidebar's top folds it to covers. In the Compact layout and themes without panels, drag the lines beside the sidebar and panel to resize them. What follows about tabs on top is of the Classic and Compact layouts, and of themes that paint no panels.

Tabs on top lead to what is playing (Now), search, your library and the queue. Click one, or press its key; `tab` and `shift+tab` go along them, also from the search box.

On any screen, `<` goes back to the screen seen before and `>` forward again, as in a browser (the last 8 each way; while you type, they are text). This is apart from `esc`, which goes up from where you are. A pane opened again starts on the last screen (not the settings); "Reopen last screen" in the settings turns that off.

While something plays or is paused, a bar at the bottom of every view shows it: on the left the cover, title, artist and, in the Classic layout with Soloist, the quality; in the middle shuffle, previous, play or pause, next and repeat over the progress bar; on the right lyrics, queue, devices and the volume slider. All of it can be clicked. The tall bar has a heart (filled when saved) and a `⋯` menu beside the names, and under it a `♪ Playing on …` line that opens Devices. Smaller bars mark a saved song with `♥` after its title. A narrower pane drops the words on the right first, then shuffle and repeat. The row that plays, and the playlist or album that plays, is marked `▸`. In a pane narrower than 60 columns or shorter than 14 rows the bar is one row, and one shorter than 8 rows has none. `?` (help) and `⚙` (settings) are at the top right of every screen, or `help` and `settings` in words with plain symbols.

Beside the volume number, `−` and `+` move it by the volume step set in the settings (down to 1%; a drag on the bar can't go below 5%), and a click on `♪` mutes, then brings the level back. A click on the time after the progress bar shows the time left, and another the length.

The screens of the tabs (Now, Search, Library, Queue, History) have the tabs on top. Every other screen, such as an album, a playlist, Devices, the settings or the help, has `‹ back` at the top left, its title beside it and its keys below; `esc` does the same.

## Features

- Liked songs have a `♥` in lists. From 60 columns, lists have column names: a click sorts, the next reverses, the third goes back. From 100 columns, lists that know it show the date added.
- Albums show their year, song count and total time. A song's page lists more by its artist.
- Your top artists over 4 weeks, 6 months or a year (`tab`, left, right or a click).
- New releases of the artists you follow. Spotify has no list of them, so opening it asks each artist: at most 25 artists (about 60 requests) and once a day; the others come first the next time.
- Search for songs, albums, artists, playlists, podcasts, episodes and audiobooks.
- Results show as you type, from three letters, with the closest match on top. Paste a Spotify link or URI into the search to open it (a song opens its page; nothing starts to play).
- A History tab (`h`): the songs played last, as Spotify keeps them, which leaves out those skipped early and shows each once.
- Your library: liked songs, saved albums, followed artists, recently played, top songs and artists, saved episodes, podcasts, audiobooks and playlists. More rows load as you reach the bottom. Sort and filter cover up to the first 500, and in Liked Songs up to the first 2,000.
- The chips above your library ([Playlists] [Albums] [Artists]) show one type. `s` in the library sorts by name, owner or recently played, and it stays sorted so. The playlists, albums and artists played last are on a line above it: click one, or press up from the top row.
- Playlists: make one (private), add, remove and move songs, and change the name, description, public or private, and cover.
- An open playlist starts with its cover, name, song count and total time (once every row is loaded), and buttons to play or shuffle it.
- Pinned playlists (`P`, or "Pin to the top" in the actions menu) stay above the others in your library, marked `*`. One further down than the rows loaded so far moves up once it loads.
- The empty Search screen lists your last ten searches: click one or choose it with down and `enter`. They are kept on this computer only; the settings clear them or turn them off.
- The queue, and a choice of device. A tall player also lists the songs around the one that plays (`▸`): those of the playlist, album or Liked Songs, in its own order and numbered. Scroll with the wheel or `j` and `k`; it returns when the song changes, or at once with `jump to now` beside the heading or the `Home` key. Click a song to play it, or the heading to open the queue. A line marks where the list ends, when its last song shows. With shuffle on, the songs before stay in the list's order under "Earlier in …", and what follows is the queue, under "Up next · shuffled"; without a playlist or album, only the queue shows. A song picked from the queue, there or in its list, plays at once: within the playlist or album if that has it, and else followed by the songs listed after it.
- A song from a playlist or album plays within it, and a liked one within Liked Songs. Recently played, top songs, and episodes go on with the next 50 of their list; under the player the whole list shows around the song, and a click there sends the 50 from it.
- Episodes go on from where you left them.
- A sleep timer that pauses the music after some minutes, or at the end of the song or the album (the run of songs from it). With "Fade out on sleep" on, the volume goes down first and comes back once paused.
- What a key did is said in a few words, dots move while something loads, and when Spotify can't be reached the pane says how old what it shows is; `r` or a click tries again.

In the edit form, `tab`, up and down move between fields, `space` changes public or private, `enter` saves and `esc` cancels. A cover is the full path of a JPEG file (`~` and quotes are fine), up to 192 KB. A description can't be emptied here. Opened from your library, the form doesn't know the description or who sees the playlist, and keeps them unless you set them.

## Actions

`♥`/`♡` after the title of the song likes it or takes that back. `⋯` (there, on the selected row, the key `.` or the right button) opens a menu of what can be done: play, like or follow, add to the queue or a playlist, go to the album or artist, open in Spotify, copy the link or the cover, or take it out of the playlist. In the Spotify-like layout, in a pane with room, the menu is a small box where the pointer was, and a click outside closes it. A click on the album's name opens it, and one on the cover shows it large, to copy or open.

## Long lists

Lists load 50 rows at a time as you scroll, and so does the playlist under the player (up to 500 rows past what plays). Spotify only tells the next few of the queue, so with shuffle off the queue list goes on with the playlist or album that plays, under a line that says those are not queued. How far back the history goes is up to Spotify.

A list opened again within 5 minutes shows the saved rows and is not asked for again, so a change made elsewhere can take that long to show. A change made in Jukebox makes it ask anew. Recently played is always asked for.

## Explicit songs

"Hide explicit songs" in the settings (off at first) leaves explicit songs and episodes out of every list, and skips one that Spotify starts by itself, pausing after several in a row. It only works while Jukebox is open, and a second or two may be heard, up to ten if the song was started elsewhere. Spotify's own explicit filter, in its app, is the reliable block.

## About a song or an artist

Click the title or an artist's name, in the player or in the bar, or press `g` and `w`. `‹ back` or `esc` goes back to exactly where you were, `tab` picks a link, `enter` follows it, `y` copies its address, `o` opens the page in the Spotify app and `a` the article. Web addresses open in the browser, through `rex open` where it works. On an artist's page, the line under their name at the top opens what there is about them, and the name plays.

A song has its credits, album, release date, track number, length and whether it is explicit. An artist has a photo, type, origin, years, members, genres, a biography and a link to the full one on Spotify. What can't be told says so.

Spotify has no credits or biography. With MusicBrainz and Wikipedia turned on in the settings, opening a page asks them, and only then:

- [MusicBrainz](https://musicbrainz.org): for a song, its ISRC, and if that finds nothing its title and first artist; for an artist, the address of their Spotify page. One request at a time and at most one a second; while it is busy the page says so and, as long as it is open, asks up to three times more, each after longer; `r` or `try again` asks at once.
- [Wikidata](https://www.wikidata.org) and [Wikipedia](https://en.wikipedia.org) (text under CC BY-SA): the entry and English article that MusicBrainz links to, never one found by name.

They get the name and version of this app, and nothing about you or your account. The last 30 pages are kept in `info.json`.

## Settings

Press `,`, or click `⚙` at the top right. The sections have a tab each: click one, or press `tab` and `shift+tab`. Up and down choose, `enter` or left and right change (a right click goes the other way), `esc` goes back. A change applies at once.

- **Looks**: layout (Spotify-like at first, compact or classic), theme (Spotify at first; amber; Nord, Dracula, Gruvbox, Midnight (pure black), Catppuccin Mocha, Tokyo Night, Rosé Pine, Everforest, deep ocean, synthwave, vinyl, matrix and a light sakura one, or a light paper one; each paints the whole pane), accent and custom color (presets, or six hex digits), color from cover (the accent follows the cover of what plays, kept readable on the background), fading background, terminal colors (none of Jukebox's own, but for the covers), high contrast (white on black, no dim text), plain symbols, words on buttons, compact rows without covers, bigger click targets (room between rows, and a click beside or below a button counts), pictures, sidebar, now-playing panel, key hints (off at first: the keys that work where you are, along the bottom).
- **Playing**: volume step, hide explicit songs, Spotify app or Soloist, true shuffle, Soloist loudness, exclusive output and cache, fade out on sleep, sleep timer.
- **Lyrics**: how they look (see [Lyrics](#lyrics)).
- **Unofficial**: what Jukebox doesn't back (see [unofficial features](#unofficial-features)).
- **Sharing**: what a Discord status and the now-playing files include (see [sharing](#sharing-what-plays)).
- **More**: recent searches and clearing them, reopen last screen, low power mode (asks Spotify less often and shows no small covers), a notification of the computer's when the song changes (off at first; Linux needs `notify-send`), the song as the pane's title, and restoring the defaults, which takes two presses. It doesn't log out. The version is at the end.

They are kept in `settings.json`, which `pictures`, `lyrics`, `player` and `normalize` also write. Where Soloist is stays apart. Font size and screen readers are up to your terminal. Soloist has no setting for audio quality: choose it in a Spotify app, under the device's quality settings ([how](https://support.spotify.com/us/article/lossless-audio-quality/)). The player shows the quality that Soloist reports.

## Unofficial features

Jukebox does not endorse, support or back these features. Spotify's Developer Terms and Policy may not allow them, so each is off unless you turn it on, under settings, **Unofficial**. Turning one on is your own choice, at your own risk: Spotify may end your app's access. Any of them will be removed if Spotify asks. Jukebox is not affiliated with or endorsed by Spotify.

They are: [DJ and saved stations](#dj-and-stations), [lyrics](#lyrics), the [listening history](#listening-history-and-recap), [Last.fm](#lastfm), [MusicBrainz and Wikipedia](#about-a-song-or-an-artist), and the [Discord status and now-playing files](#sharing-what-plays). Each of the outside services says what it is sent, and while it is off nothing is sent to it.

## Covers

From 54 columns the cover is beside the player, growing with the pane. In a pane 60 columns or wider, the bar under a list has a small one, and where there is room for several, each row of a list and of "Up next" is two lines beside its cover: the title, then the artist, album and year. Shorter and narrower panes keep rows of one line, without covers.

In a small pane the player has no bar under it, and where the songs around the current one don't fit, a line names the next: `Next: …`. Below 9 rows or 28 columns it is a mini player without tabs: the title, the buttons and the progress bar. In a pane of one or two rows that is all that shows, whatever the view, and keys that would open another view do nothing there.

Small covers are Spotify's smallest pictures, downloaded only for the rows on screen. The newest 1000 are kept, about 80 MB, in `thumbs` in the folder below. Until one arrives, a dim square holds its place. Rows without a picture of Spotify's own, such as playlists with a mosaic of covers, keep the square.

- It can be Spotify's own picture. This is **experimental**: Rex's Lua has no public way to show pictures, so `install` adds [RexKit](https://github.com/ZBGC/rexkit)'s Lua kit for it.
- **macOS and Linux** need Perl for that. **Windows** needs the [`rexkit` program](https://github.com/ZBGC/rexkit), 0.2.13 or later, on the `PATH`, where its installer puts it, or named by `REXKIT_BIN`. Run `rex config reload` after installing or updating it.
- Where it isn't possible, the cover is drawn with colored characters. `rexkit-jukebox pictures off` draws it that way; `pictures on` goes back.

## Play on this computer with Soloist

[Spotify Soloist](https://developer.spotify.com/personal/documentation/soloist) is Spotify's own player without a window, for Linux, Apple Silicon Macs and x86_64 Windows. Download it, then:

```bash
rexkit-jukebox setup soloist PATH_TO_SOLOIST
```

It has Soloist ask for your Soloist API key, which Jukebox never sees, and chooses Soloist to play. `rexkit-jukebox soloist PATH` and `player soloist` do the last two alone.

Or choose it for one pane: `rex block new dev.rexkit.jukebox.player '{"player":"soloist"}'`. `rexkit-jukebox player app` goes back.

With Soloist set up, the devices (`d`) also have a row to play with it, and one to go back to the Spotify app.

With Soloist chosen, playing starts it if it isn't running, and plays on this computer, as a device named Rex. The first time, you may have to pick Rex once in a Spotify app. A Soloist that Jukebox started is stopped after 10 minutes without music.

`rexkit-jukebox normalize off|quiet|normal|loud|auto` sets its volume normalization, from the next time Jukebox starts it.

`rexkit-jukebox output` lists the computer's outputs on Windows, `rexkit-jukebox output 2` takes the second, and `rexkit-jukebox output default` goes back. The settings also have exclusive output and a limit for Soloist's cache. All apply from its next start.

## Lyrics

`l`, or `lyrics` in the player and the bar, opens and closes the lyrics on every screen. They take room of their own, and the bar stays. `esc` or their `‹ back` closes them; the wheel over them scrolls words that have no times. The lyrics card beside the view has two icons: one opens them with the pane zoomed to fill its window, the other opens them as usual. Over a pane at least 60 columns wide they have icons at the top right: about the artist, close (the microphone), the song's menu, zoom the pane or undo that, and close.

"Shown as" in the settings chooses between:

- **side panel** (at first): at the right, while you go on browsing. A pane narrower than the panel and 44 columns more shows them full.
- **full**: everything above the bar. Up, down, PgUp and PgDn scroll, `space` plays or pauses.
- **bottom strip**: a few lines above the bar.

The settings also have large half-block letters (only for plain Latin letters, digits and punctuation; other lines stay normal), bold, italic where your terminal shows it, alignment, line spacing, the lines of the strip, the width of the panel, the colors of the current line, the other lines and the background, and opacity. Where panels are painted and no colors are chosen, the lyrics sit on a deep color of the cover, the current line white and the others in shades of it. The font is Rex's own, and nothing shows through: opacity only fades the words toward what is behind them. With "Plain symbols" on, letters are not enlarged.

Lyrics are off. They come from [LRCLIB](https://lrclib.net), not from Spotify, and LRCLIB gets the title, artist, album and length of each song whose lyrics you look at. Where it has no timed copy within two seconds of the song's length, it is asked once more by title and artist alone, and the times of another cut may run early or late. Words without times are shown only when no copy has them with times, and are marked "No synced lyrics". **Spotify's [Developer Policy](https://developer.spotify.com/personal/documentation/policy) (III.5) doesn't allow lyrics from another service, so Spotify may end your app's access.** To turn them on anyway: the settings, or `rexkit-jukebox lyrics on`.

## Sharing what plays

Off until you turn it on, under settings, Unofficial. Under Sharing you choose whether the album, cover, time left and a link go along, and whether a paused song still counts.

- **Discord status.** It reads "Listening to" and the song's title, then the artist and "via Jukebox in Rex". Discord still wants an application for it, so make one of your own at <https://discord.com/developers/applications>, copy its application ID and run `rexkit-jukebox discord <ID>`. Discord has to be running on the same computer, and not as administrator.
- **Now-playing files.** `nowplaying.txt` (`artist - title`) and `nowplaying.json` in Jukebox's folder, for stream overlays, status bars and scripts.

One background process does both. It ends when sharing is turned off, or after ten minutes with nothing playing.

## DJ and stations

Both are off until you turn them on, under settings, Unofficial.

`D` starts Spotify's DJ, as do the DJ row under Liked Songs in the sidebar, the ring button in the tall bottom bar, `rexkit-jukebox dj` and the Rex method `dj`. While it plays on this computer with Soloist, the row, the button, `D` and the method skip to its next set; on another device they ask for the DJ again. Spotify doesn't document this, so it can stop working.

Mixes, the daylist and radio can be played but not looked into. Paste the link in the search, then choose **Save as a station** in its actions (`.`), or run `rexkit-jukebox station add NAME LINK`. Saved ones are under **DJ and stations** in the library.

## Listening history and recap

Off until you turn it on, in the settings or with `rexkit-jukebox history on`. It is kept only on this computer, and shown under **Your recap** in the library and by `rexkit-jukebox recap week|month|all`. `rexkit-jukebox history erase` deletes it. Plays made while nothing of Jukebox runs can be missed. **Spotify's Developer Policy restricts listening statistics.**

## Last.fm

Create an API account at <https://www.last.fm/api/account/create>, then run `rexkit-jukebox setup lastfm`. From then on Last.fm gets the title, artist, album, length and start time of songs you hear while Jukebox runs (the switch is under settings, Unofficial): a song counts after half of it or four minutes, and ones that can't be sent wait. `rexkit-jukebox lastfm off` stops it.

## Not possible

Spotify doesn't offer these to third-party apps, so Jukebox doesn't have them:

- AI or prompted playlists.
- The home feed, Jam, and looking into made-for-you mixes, the daylist or radio (they can be started, see below).
- Friend activity and playlist folders.
- The autoplay switch, smart shuffle, crossfade, equalizer and playback speed.
- Video and canvas.
- Offline listening.
- Spotify's own lyrics.

## How often it asks Spotify

While a pane is open, it asks what is playing every 10 seconds or at the end of the song, every 30 seconds when paused, and every minute when there is nothing. Low power mode, in the settings, asks less often.

When Spotify says there were too many requests, Jukebox records which kind, without IDs, names or search text, and `rexkit-jukebox doctor` lists the latest ones. Until the wait ends it doesn't read the same thing again, though it still sends what you press. Lists seen in the last 5 minutes are not asked for again (see [long lists](#long-lists)).

While Soloist plays on this computer, a background process listens to Soloist instead. For that, Jukebox starts Soloist with a local socket that has no password and is reachable from this computer only.

## What it saves

Login tokens are in `tokens.json`, in `%APPDATA%\rexkit-jukebox` on Windows and `~/.config/rexkit-jukebox` elsewhere. Settings, the last thing shown, the rows of up to 30 lists and the record of rate limits are kept there too. Anyone who can read the tokens can control your playback. `rexkit-jukebox logout` deletes the login and what was saved about your account; settings stay. Spotify ends a login after 6 months; then log in again.

## Resource use

Measured on v0.3.1 on 1 January 2027 on Windows 10, with a Ryzen 7 9800X3D (8 cores, 16 threads). Each figure is the median of three runs of 100 seconds, each started with the song rewound, with the app's window in front, on its Home page with the panel of what is playing open, and no keyboard or mouse input. Rex and the Spotify app were both freshly started and filled the same 2560 x 1440 screen, with Jukebox's pane taking all of Rex. The Spotify app was streaming lossless audio. Without lyrics the song was "20200229 2" by Mac DeMarco; with lyrics, "PPP" by Beach House.

Memory is the private working set, which Task Manager shows as "Memory", summed over the processes. CPU is worked out from the cycles that each process used. "Of one core" is that share of a single core; "Task Manager" divides it by the 16 threads, which is the scale Task Manager uses (worked out, not read from it).

| Without lyrics | Memory | CPU, Task Manager | CPU, of one core |
| --- | --- | --- | --- |
| Jukebox | 2.0 MB | 0.01% | 0.23% |
| Soloist, the audio player | 40.0 MB | 0.03% | 0.50% |
| RexKit's picture helper (for covers) | 2.0 MB | under 0.01% | 0.01% |
| Added to Rex to draw the pane | about 26 MB | about 0.06% | about 0.96% |
| **Jukebox in all, Rex already open** | **70 MB** | **0.11%** | **1.70%** |
| Jukebox, counting all of Rex | 193 MB | 0.12% | 1.98% |
| **Spotify desktop app** | **591 MB** | **0.11%** | **1.75%** |

| With lyrics | Memory | CPU, Task Manager | CPU, of one core |
| --- | --- | --- | --- |
| Jukebox | 2.1 MB | 0.02% | 0.27% |
| Soloist, the audio player | 46.1 MB | 0.03% | 0.52% |
| RexKit's picture helper (for covers) | 1.8 MB | under 0.01% | 0.02% |
| Added to Rex to draw the pane | about 47 MB | about 0.07% | about 1.09% |
| **Jukebox in all, Rex already open** | **97 MB** | **0.12%** | **1.90%** |
| Jukebox, counting all of Rex | 223 MB | 0.14% | 2.16% |
| **Spotify desktop app** | **591 MB** | **0.12%** | **1.87%** |

- With the pane closed, Soloist alone used 42 MB without lyrics and 47 MB with them, and about 0.5% of one core.
- What Rex adds is Rex with the pane open less Rex with it closed (148 MB against 123 MB without lyrics, 173 MB against 126 MB with them). It is a difference of two measurements, so it is the roughest figure.
- Counting committed memory instead, which includes memory that is not in RAM, Jukebox used 99 MB and 129 MB, and the Spotify app about 705 MB.
- Jukebox starts a short program each time the pane changes, and those are much of its own CPU time.
- The graphics processor isn't measured, for either.
- Soloist is Spotify's own program, and its memory differs between sittings: 40 to 55 MB has been seen just after a start.
- One computer in one sitting: take the figures as a guide.
