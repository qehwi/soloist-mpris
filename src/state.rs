//! Shared playback state — the single source of truth between the WebSocket
//! session and the MPRIS layer.

use std::time::Duration;

use crate::ws::message::{CoverImage, PlaybackStateStatus, WsMessage};

/// Playback status, mirroring MPRIS `PlaybackStatus`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PlaybackStatus {
    /// Playback is active.
    Playing,
    /// Playback is paused.
    Paused,
    /// Nothing is currently selected for playback.
    #[default]
    Stopped,
}

/// Repeat mode, mirroring MPRIS `LoopStatus`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Repeat {
    /// Repeat is off.
    #[default]
    None,
    /// Repeat the current track.
    Track,
    /// Repeat the current context/playlist.
    Playlist,
}

/// Metadata for the currently selected track.
#[derive(Debug, Clone, Default)]
pub struct Track {
    /// Track title.
    pub title: String,
    /// Artist names.
    pub artists: Vec<String>,
    /// Album name.
    pub album: String,
    /// URL of the largest available cover image.
    pub art_url: Option<String>,
    /// Spotify URI (e.g. `spotify:track:...`).
    pub uri: String,
    /// Track length, if known.
    pub duration: Option<Duration>,
}

impl From<Track> for mpris_server::Metadata {
    fn from(value: Track) -> Self {
        let Track {
            title,
            artists,
            album,
            art_url,
            duration,
            ..
        } = value;

        let mut builder = Self::builder().title(title).artist(artists).album(album);

        if let Some(art_url) = art_url {
            builder = builder.art_url(art_url);
        }
        if let Some(duration) = duration {
            builder = builder.length(mpris_server::Time::from_millis(
                duration.as_millis().try_into().unwrap_or(0),
            ));
        }

        builder.build()
    }
}

/// The full, mutable player state.
#[derive(Debug, Clone, Default)]
pub struct PlayerState {
    /// Playback status.
    pub status: PlaybackStatus,
    /// Currently selected track.
    pub track: Track,
    /// Playback position.
    pub position: Duration,
    /// Playback volume in the range `0.0..=1.0`.
    pub volume: f64,
    /// Whether shuffle is enabled.
    pub shuffle: bool,
    /// Repeat mode.
    pub repeat: Repeat,
}

impl PlayerState {
    /// Apply a parsed WebSocket message to this state.
    pub fn apply(&mut self, ws_message: WsMessage) {
        match ws_message {
            WsMessage::PlaybackState {
                status,
                item,
                position,
            } => {
                self.status = match status {
                    PlaybackStateStatus::Playing => PlaybackStatus::Playing,
                    PlaybackStateStatus::Paused => PlaybackStatus::Paused,
                    PlaybackStateStatus::Buffering => self.status,
                    PlaybackStateStatus::Idle => PlaybackStatus::Stopped,
                };
                self.track = Track {
                    title: item.decorations.identity.name,
                    artists: item
                        .decorations
                        .creators
                        .iter()
                        .map(|c| c.entity.decorations.identity.name.clone())
                        .collect(),
                    album: item
                        .decorations
                        .parent
                        .as_ref()
                        .map(|parent| parent.entity.decorations.identity.name.clone())
                        .unwrap_or_default(),
                    art_url: item
                        .decorations
                        .visual_identity
                        .as_ref()
                        .and_then(|visual| best_art_url(&visual.cover)),
                    uri: item.uri,
                    duration: Some(millis(item.decorations.playback.duration_ms)),
                };
                self.position = millis(position.position_ms);
            }
            WsMessage::Ignore | WsMessage::CommandResult { .. } | WsMessage::Error { .. } => (),
        }
    }
}

/// Convert a signed millisecond count into a [`Duration`], clamping negative
/// values to zero.
fn millis(ms: i64) -> Duration {
    Duration::from_millis(u64::try_from(ms).unwrap_or(0))
}

/// Pick the URL of the largest available cover image.
fn best_art_url(cover: &[CoverImage]) -> Option<String> {
    const SIZE_RANK: [&str; 4] = ["xlarge", "large", "default", "small"];

    SIZE_RANK
        .iter()
        .copied()
        .find_map(|size| {
            cover
                .iter()
                .find(|image| image.size.as_deref() == Some(size))
        })
        .or_else(|| cover.last())
        .map(|image| image.url.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cover(size: &str) -> CoverImage {
        CoverImage {
            url: format!("https://example.com/{size}.jpg"),
            size: Some(size.to_owned()),
        }
    }

    #[test]
    fn millis_clamps_negative_values() {
        assert_eq!(millis(-1), Duration::ZERO);
        assert_eq!(millis(1500), Duration::from_millis(1500));
    }

    #[test]
    fn best_art_url_prefers_largest() {
        let covers = vec![
            cover("small"),
            cover("default"),
            cover("large"),
            cover("xlarge"),
        ];

        assert_eq!(
            best_art_url(&covers).as_deref(),
            Some("https://example.com/xlarge.jpg")
        );
    }

    #[test]
    fn best_art_url_falls_back_to_last() {
        let covers = vec![cover("tiny"), cover("medium")];

        assert_eq!(
            best_art_url(&covers).as_deref(),
            Some("https://example.com/medium.jpg")
        );
    }
}
