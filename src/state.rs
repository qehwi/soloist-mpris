//! Shared playback state — the single source of truth between the WebSocket
//! session and the MPRIS layer.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::ws::message::{
    CoverImage, PlaybackOptions, PlaybackStateItem, PlaybackStatePosition, PlaybackStateStatus,
    RepeatMode, WsMessage,
};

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

/// Position anchor reported by soloist, used to interpolate position locally.
#[derive(Debug, Clone, Default)]
pub struct PositionAnchor {
    /// Position in milliseconds at [`Self::timestamp_ms`].
    pub position_ms: i64,
    /// Server wall-clock time (Unix epoch milliseconds) of the anchor.
    pub timestamp_ms: i64,
    /// Playback speed multiplier (`0.0` = not advancing).
    pub speed: f64,
}

/// The full, mutable player state.
#[derive(Debug, Clone, Default)]
pub struct PlayerState {
    /// Playback status.
    pub status: PlaybackStatus,
    /// Currently selected track.
    pub track: Track,
    /// Position anchor used for local interpolation.
    pub position_anchor: PositionAnchor,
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
                volume,
                options,
                ..
            } => {
                self.apply_status(status);
                self.track = track_from_item(&item);
                self.position_anchor = anchor_from(&position);
                if let Some(volume) = volume {
                    self.volume = volume_fraction(volume);
                }
                if let Some(options) = options {
                    self.apply_options(&options);
                }
            }
            WsMessage::PositionSync { position } => {
                self.position_anchor = anchor_from(&position);
            }
            WsMessage::PlaybackChanged { status } => {
                self.apply_status(status);
            }
            WsMessage::VolumeChanged { volume } => {
                self.volume = volume_fraction(volume);
            }
            WsMessage::OptionsChanged { options } => {
                self.apply_options(&options);
            }
            WsMessage::TrackChanged { item } => {
                self.track = track_from_item(&item);
            }
            WsMessage::Ignore
            | WsMessage::CommandResult { .. }
            | WsMessage::Error { .. }
            | WsMessage::AuthState { .. }
            | WsMessage::DeviceChanged { .. }
            | WsMessage::ContextChanged { .. }
            | WsMessage::QueueChanged { .. } => (),
        }
    }

    /// Apply a playback status, preserving the previous status while buffering.
    const fn apply_status(&mut self, status: PlaybackStateStatus) {
        self.status = match status {
            PlaybackStateStatus::Playing => PlaybackStatus::Playing,
            PlaybackStateStatus::Paused => PlaybackStatus::Paused,
            PlaybackStateStatus::Buffering => self.status,
            PlaybackStateStatus::Idle => PlaybackStatus::Stopped,
        };
    }

    /// Apply playback options.
    const fn apply_options(&mut self, options: &PlaybackOptions) {
        self.shuffle = options.shuffle;
        self.repeat = repeat_from(options.repeat);
    }

    /// Current interpolated position in milliseconds.
    #[must_use]
    pub fn position_ms(&self) -> i64 {
        interpolate_position(&self.position_anchor, system_now_ms())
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

/// Build a [`Track`] from a playback item.
fn track_from_item(item: &PlaybackStateItem) -> Track {
    Track {
        title: item.decorations.identity.name.clone(),
        artists: item
            .decorations
            .creators
            .iter()
            .map(|creator| creator.entity.decorations.identity.name.clone())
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
        uri: item.uri.clone(),
        duration: Some(millis(item.decorations.playback.duration_ms)),
    }
}

/// Convert a soloist volume percentage into an MPRIS `0.0..=1.0` fraction.
fn volume_fraction(percent: u8) -> f64 {
    f64::from(percent).min(100.0) / 100.0
}

/// Map soloist's repeat mode onto our MPRIS-facing [`Repeat`].
const fn repeat_from(mode: RepeatMode) -> Repeat {
    match mode {
        RepeatMode::Off => Repeat::None,
        RepeatMode::Context => Repeat::Playlist,
        RepeatMode::Track => Repeat::Track,
    }
}

/// Build a position anchor from a soloist position event.
const fn anchor_from(position: &PlaybackStatePosition) -> PositionAnchor {
    PositionAnchor {
        position_ms: position.position_ms,
        timestamp_ms: position.timestamp_ms,
        speed: position.speed,
    }
}

/// Interpolate a position from an anchor at a given wall-clock time.
#[allow(
    clippy::as_conversions,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn interpolate_position(anchor: &PositionAnchor, now_ms: i64) -> i64 {
    if anchor.speed <= 0.0 {
        return anchor.position_ms.max(0);
    }
    let elapsed = now_ms.saturating_sub(anchor.timestamp_ms).max(0);
    let delta = (elapsed as f64 * anchor.speed) as i64;
    anchor.position_ms.saturating_add(delta).max(0)
}

/// Current wall-clock time in Unix epoch milliseconds.
fn system_now_ms() -> i64 {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    i64::try_from(millis).unwrap_or(i64::MAX)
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

    fn assert_f64_close(actual: f64, expected: f64) {
        assert!((actual - expected).abs() < 1e-9);
    }

    #[test]
    fn volume_fraction_scales_and_clamps() {
        assert_f64_close(volume_fraction(0), 0.0);
        assert_f64_close(volume_fraction(50), 0.5);
        assert_f64_close(volume_fraction(100), 1.0);
        assert_f64_close(volume_fraction(200), 1.0);
    }

    #[test]
    fn repeat_mode_maps_to_repeat() {
        assert_eq!(repeat_from(RepeatMode::Off), Repeat::None);
        assert_eq!(repeat_from(RepeatMode::Context), Repeat::Playlist);
        assert_eq!(repeat_from(RepeatMode::Track), Repeat::Track);
    }

    #[test]
    fn apply_volume_changed_sets_volume() {
        let mut state = PlayerState::default();
        state.apply(WsMessage::VolumeChanged { volume: 50 });
        assert_f64_close(state.volume, 0.5);
    }

    #[test]
    fn apply_options_changed_sets_shuffle_and_repeat() {
        let mut state = PlayerState::default();
        state.apply(WsMessage::OptionsChanged {
            options: PlaybackOptions {
                shuffle: true,
                repeat: RepeatMode::Track,
            },
        });
        assert!(state.shuffle);
        assert_eq!(state.repeat, Repeat::Track);
    }

    #[test]
    fn interpolates_position_from_anchor() {
        let anchor = PositionAnchor {
            position_ms: 10_000,
            timestamp_ms: 0,
            speed: 1.0,
        };
        assert_eq!(interpolate_position(&anchor, 5_000), 15_000);
        assert_eq!(interpolate_position(&anchor, 0), 10_000);
    }

    #[test]
    fn interpolate_position_stays_when_paused() {
        let anchor = PositionAnchor {
            position_ms: 10_000,
            timestamp_ms: 0,
            speed: 0.0,
        };
        assert_eq!(interpolate_position(&anchor, 5_000), 10_000);
    }

    #[test]
    fn interpolate_position_clamps_before_anchor() {
        let anchor = PositionAnchor {
            position_ms: 5_000,
            timestamp_ms: 10_000,
            speed: 1.0,
        };
        assert_eq!(interpolate_position(&anchor, 2_000), 5_000);
    }
}
