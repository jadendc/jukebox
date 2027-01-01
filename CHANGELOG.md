# Changelog

## 0.3.1 - 2027-01-01

### New

- **Icons for the lyrics, as in Spotify.** The card beside the view has two: full screen and expand. Lyrics over a wide pane have the artist, the microphone, the song's menu, full screen and close. Full screen zooms the pane to fill its window, and closing the lyrics gives the window back.

### Changed

- **Artist pages** are headed like an album's: their photo, their name in large letters, and buttons to play, shuffle, follow and read about them. A click on the name or photo there opens what there is about them, instead of playing their songs.
- **Lyrics** that are aligned left sit in a column in the middle of a wide pane, as in Spotify, instead of at its edge.
- **Help** shows the keys on cards by what they are for, each key as a cap, side by side in a wide pane. The arrows and the mouse wheel scroll it, as well as PgUp and PgDn.
- Rex's Lua process holds about 9 MB less while a pane is open, and the program is smaller (3.7 MB, from 4.9).
- New screenshots and demo. The resource chart and tables are measured again, with the Spotify app beside them.

### Fixed

- No album column over an artist's releases.

## 0.3.0 - 2027-01-01

### New

- **DJ.** Start Spotify's DJ from its row in the sidebar, its button in the bottom bar, `D`, the `dj` command or the Rex method. While it plays, a click on the button skips to its next set.
- **Saved stations.** Mixes, the daylist, radio and other playlists that Spotify makes can be saved by their link and played by name (`station add`, `station play`).
- **Last.fm scrobbling**, with an API account of your own (`setup lastfm`).
- **Listening history and recap.** Opt in, and your top songs and artists of the week, month or all time are kept on this computer only.
- **True shuffle.** An optional setting that has the shuffle button of a list pick a uniformly random order.
- **Soloist audio options:** the output device, exclusive output and the cache size.
- **Song pages show the song's cover.**
- **An Unofficial tab** in the settings for what Jukebox does not back: DJ, saved stations, lyrics, the listening history, Last.fm, MusicBrainz, Wikipedia, the Discord status and the now-playing files. All of it is off until you turn it on.
- A Key hints setting, and the version of Jukebox at the end of the settings.

### Changed

- A right click opens a small menu where the pointer is, in the spotify-like layout.
- The settings are cards under headings, with switches.
- A click in the settings, a menu or the recent searches counts only on the thing itself, not anywhere on its line. Bigger click targets keeps the whole line.
- The keys that work are hidden unless Key hints is on, and then are along the bottom.
- The tall bottom bar stays while nothing plays, and the now-playing panel is folded until something does.
- There is room under the cover in the bottom bar.
- While this computer plays, the songs under the player come from Soloist, with your queue and autoplay marked.
- Search puts Spotify's own best match first.
- On an artist's page, the line under their name opens what there is about them.

### Fixed

- Lyrics are found when LRCLIB's copy of a song is another length than Spotify's. Their times are kept, and may be off for such a song.
- Lyrics without times are only shown when LRCLIB has no timed copy, and say that they are not synced.
- The artist's photo in the side panel is no longer drawn in blocks while a song's or an artist's page is open.

## 0.2.1 - 2027-01-01

- The install command uses `--locked`, so that it builds with the versions that were tested.
- A lock that one process took over from a slow one is no longer removed when the slow one ends.

## 0.2.0 - 2026-12-31

- The sung line of the lyrics moves without starting the program again for each line.
- A click on the volume bar no longer drops the volume to 0 after a song was dragged and let go outside the list.
- Redrawing takes less CPU: the search box and large names no longer read a system font once their picture is saved.
- On panels the scrollbar is a thin gray thumb without a track, instead of a line in the accent color.
- The Spotify layout looks and reflows more like Spotify's desktop app: dark panels, a top bar, Home with cover cards, headers for albums, playlists and artists, cards in the panel of what is playing, and lyrics on the cover's color.
- Roomy panes that show pictures have taller bars with round, drawn buttons and a larger cover, and artist and song pages have their name in large letters.
- An album's page is laid out like the desktop app's: large name, artist, year and length, round play and shuffle buttons, and numbered songs. The panel of what is playing is headed by what the music plays from, with the album's name under it.
- Song, playlist and credit names are bold white with the columns beside them gray, and the panel's lyrics wrap inside their card.
- The speaker on the tall bar mutes and unmutes.
- The device list opens even while Spotify says playback can't be moved, instead of the button and `d` doing nothing.
- The heart and the menu on the tall bar are larger, beside both the title and the artist.
- The lyrics in the panel stand in from the edges of their card.
- Lyrics are no longer asked for before a song's title, artist and length are known, which LRCLIB answered with HTTP 400.
- Lyrics sit on a deep color of the cover, with the sung line white and the others in lighter and fainter shades of it.
- The side panel has a button that collapses it to a strip, and more room above its cover.
- The side panel scrolls under its names, with a larger cover and artist photo and more of the lyrics, biography and queue.
- The Spotify theme is now the default. A theme you chose is kept, and the earlier default is called `amber`.
- "Show all" on Home lists every loaded top artist and song.
- The queue says when nothing is queued.
- The README compares memory and CPU use with the Spotify desktop app, counting what Rex takes to draw the pane, on Task Manager's scale and as a share of one core. The guide says how they were measured. Both have new pictures.

## 0.1.0 - 2026-12-31

- Jukebox has a repository of its own.
- Rate limits are recorded (`rexkit-jukebox doctor`), and an endpoint that asked to wait isn't asked again until then.
- A list opened again within 5 minutes costs no request.
- Releases are made from these notes.
