# Changelog

## Unreleased

### Added

- `scripts/replay.py` times single events, and `JUKEBOX_LOG` names a file that gets a line for each run of the program.
- The benchmark says what each kind of process takes, and can measure with the song paused, with lyrics open or without pictures.
- `Stop Soloist when paused`, after 2 minutes or 1 instead of 10, to free its memory sooner.

### Fixed

- A sleep timer for the end of a song or album no longer asks Spotify what plays every 20 seconds where this computer plays.

### Changed

- In low power mode, an idle pane is looked at once a minute, not every 10 seconds.
- The pane styles a line once, not each time it is drawn, and no longer looks at its small pictures' files every two seconds.
- In low power mode, Soloist's covers are taken at 300 pixels, as the Web API's are, not 640.
- A drag, such as on the volume or a scrollbar, runs the program at most every 50 ms with where it has got to, not once for each movement.
- Saved lists leave out what a row doesn't say, which makes a long one over a third smaller and quicker to read for each key.
- Soloist's cache is kept to 1000 MB unless a size or `no limit` is chosen in the settings; it had none. `doctor` says how much it holds.


## 0.3.3 - 2027-01-02

### Fixed

- Two panes with different drawers open no longer make each other ask Spotify again and again.
- A drawer list that failed to load can be asked for again with a click, and so can the devices, on `Connect`.
- Scrolling the drawer no longer leaves the panel of what is playing scrolled.
- In a wide pane, Tab goes on to Queue and Recently played instead of opening and shutting the drawer.
- The box under the search box says why it finds nothing for one letter, a link or while Spotify limits requests, instead of `Looking…` for good.
- Text pasted into the search box goes into it on every screen, not only on lists.
- An accent color of your own, such as white, stays readable on the light themes.
- What was just done, such as setting the sleep timer, is said on lists that are empty, loading or failed too.
- Turning `Now-playing files` off while Discord stays on empties the files, which kept naming the last song.
- The sort menu no longer stays open on the next playlist.
- The spans above your top artists no longer hide while something else is said there.
- With Discord or the now-playing files on, panes are no longer woken every 5 seconds while nothing changes.
- The copy of a cover for the bar takes no room of its own, and goes when the cover does.
- Drawn pictures that went unused for 30 days are removed, and logging out removes them all, with the covers of the top result and of `About the artist`.

### Added

- `O` opens the sort menu of a playlist, and the arrows and Enter work in it. Its button shows which way the list is sorted.
- Help and the tour say what right and double clicks do, and help lists the drawer's keys and how to forget a pick.
- Backspace goes back wherever Esc does, and `j` and `k` scroll the help.
- Your top songs can be of the last 4 weeks, 6 months or year, as your top artists can.
- `New playlist…` and `c` in `Add to which playlist?` make a playlist with the songs in it.
- Your top songs of the span that shows can be saved as a playlist, with `c` or the button beside the spans.
- Podcast episodes show the day they came out, and `About it` tells what one is about.
- Artist pages have `Appears on`, with the compilations and other albums that the artist is on.
- Rex methods `like`, `shuffle`, `repeat_mode`, `volume_up` and `volume_down`.

### Changed

- Picking a song from the box under the search box leaves you on your page.
- `Clear recent searches` and `Remove from stations` are asked about a second time, and unliking says that `f` takes it back.
- With Soloist, the song shown is compared with the one it plays every 30 seconds, not 10, which starts a third as many processes. A wrong name can stay that much longer.
- The index of covers is written once for every four that are got, not for each.
- A long list is read once for each page that is loaded, not twice.

## 0.3.2 - 2027-01-02

### Changed

- The shuffle button on a page only turns shuffle on or off, and play then starts in that order.
- Playing a playlist, album or Liked Songs leaves you on its page.
- Shuffle stays on when another song or list is started.
- Scrolling runs the program far less often, and 1000 small covers are kept, not 200, so a long
  list no longer gets the same ones again and again.
- The amber theme paints the pane and has the bottom bar, as the others do. "Terminal colors" keeps
  your terminal's own.
- Playlists and Liked Songs no longer have a column for the year a song came out.
- The queue under the player numbers what is coming, marks what plays, says which list comes next
  and rules off the names of its columns.
- The library's filters and the button back are round, as in the app. The sidebar no longer has one
  for artists.
- Liked Songs has a header with its cover, buttons to play and shuffle, a search box and an order
  menu, as a playlist does.
- Ten more themes: Midnight (pure black), Catppuccin Mocha, Tokyo Night, Rosé Pine, Everforest, deep ocean, synthwave, vinyl, matrix and a light sakura one.
- "About the artist" is written on the artist's photo in the card beside the view.
- Pictures in the card beside the view are cut off as they scroll out of it, as in the app, and no
  longer turn into blocks.
- The search box keeps its shape while words are typed in it.
- A click on `All`, `Songs` and the other tabs of a search shows that type.
- A click on a line of timed lyrics, over the view or on the card beside it, goes to where it is
  sung. The card's two icons still open the lyrics.
- Typing in the search box keeps what shows and lists what is found under the box. `Enter` or
  `View all results` goes on to the search screen.
- A playlist's header has a search box and a `Custom order` menu, as in the app: sort by title,
  artist, album, date added or duration, and view it as a list or compact.
- In a wide pane the queue, Recently played and the devices open right of the view, as in the app.
  Clicking the device that plays shows its playing quality, which only Soloist tells.
- Songs in playlists, Liked Songs and the Now page are numbered beside their covers, and say how
  long ago they were added.
- **Recent searches** drop from the search box over what shows, as in Spotify, and list what you picked from searches: the song, album, artist or playlist with its cover, each with a button to forget it. The words that were kept before are dropped.
- The top bar of a tall pane has a row of space over it.
- The back and forward arrows at the top have no circle around them.

### Fixed

- The side panel scrolls smoothly: the program no longer runs for each notch of the wheel, and a
  fast spin no longer freezes it.
- A picture scrolled partly out of the side panel is no longer written anew at each step.
- Liked Songs on Home has its own cover, as in the sidebar, not a plain green square.
- The side panel's scrollbar no longer leaves a dark bar beside the cover's tint.
- Writing words on a picture takes about 5 MB of memory, not about 20.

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
