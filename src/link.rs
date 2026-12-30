//! Links and URIs of Spotify, as pasted into the search.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

/// What has a list or a page to open.
const KINDS: [&str; 7] = [
    "track",
    "album",
    "artist",
    "playlist",
    "show",
    "episode",
    "audiobook",
];

/// The kind and ID of a URI such as `spotify:album:abc`, or of a link of `open.spotify.com`.
/// `None` for anything else. Only letters and digits get through, as the ID goes into an address.
pub(crate) fn parts(text: &str) -> Option<(&str, &str)> {
    let text = text.trim();
    let (kind, id) = if let Some(uri) = text.strip_prefix("spotify:") {
        uri.split_once(':')?
    } else {
        let bare = text.strip_prefix("https://").unwrap_or(text);
        let path = bare.strip_prefix("open.spotify.com/")?;
        // What follows says who shared it.
        let path = path.split(['?', '#']).next()?.trim_end_matches('/');
        // Some links name the language first, as `intl-de/`.
        let path = match path.split_once('/') {
            Some((first, rest)) if first.starts_with("intl-") => rest,
            _ => path,
        };
        path.split_once('/')?
    };
    let plain = !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric());
    (plain && KINDS.contains(&kind)).then_some((kind, id))
}

/// The same as a URI.
pub(crate) fn uri(text: &str) -> Option<String> {
    parts(text).map(|(kind, id)| format!("spotify:{kind}:{id}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_links_and_uris_and_nothing_else() {
        for text in [
            "spotify:track:4uL",
            " https://open.spotify.com/track/4uL?si=x ",
            "open.spotify.com/intl-de/track/4uL/",
        ] {
            assert_eq!(uri(text).as_deref(), Some("spotify:track:4uL"), "{text}");
        }
        for text in [
            "daft punk",
            "spotify:user:x",
            "spotify:track:",
            "spotify:track:a/../me",
            "https://example.com/track/4uL",
            "https://open.spotify.com/",
        ] {
            assert_eq!(uri(text), None, "{text}");
        }
    }
}
