# Changelog

## Unreleased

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
