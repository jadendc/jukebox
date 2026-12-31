# Changelog

## Unreleased

- The Spotify layout looks and reflows more like Spotify's desktop app: dark panels, a top bar, Home with cover cards, large headers for albums, playlists and artists, cards in the panel of what is playing, and lyrics on the cover's color.
- The Spotify theme is now the default. A theme you chose is kept, and the earlier default is called `amber`.
- "Show all" on Home lists every loaded top artist and song.
- The queue says when nothing is queued.

## 0.1.0 - 2026-12-31

- Jukebox has a repository of its own.
- Rate limits are recorded (`rexkit-jukebox doctor`), and an endpoint that asked to wait isn't asked again until then.
- A list opened again within 5 minutes costs no request.
- Releases are made from these notes.
