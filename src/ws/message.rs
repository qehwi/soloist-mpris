//! Serde data-transfer objects for the soloist WebSocket protocol.
//!
//! These types mirror the JSON messages emitted by soloist's WebSocket server
//! and exist only to deserialize them. Unknown fields and message types are
//! ignored rather than rejected.

use serde::Deserialize;

/// A single message from the soloist WebSocket.
///
/// TODO: model the remaining message types (`auth_state`, `track_changed`,
/// `playback_changed`, `volume_changed`, `position_sync`, `queue_changed`,
/// `device_changed`) and replace [`WsMessage::Ignore`] with explicit variants.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WsMessage {
    /// A full playback-state snapshot.
    PlaybackState {
        /// Playback status.
        status: PlaybackStateStatus,
        /// The currently selected item/track.
        item: PlaybackStateItem,
        /// Playback position snapshot.
        position: PlaybackStatePosition,
    },

    /// A control command was accepted.
    CommandResult {
        /// The accepted command name.
        command: String,
    },

    /// The server rejected a message.
    Error {
        /// Human-readable error description.
        message: String,
    },

    /// Any message type not explicitly modeled above.
    #[serde(other)]
    Ignore,
}

/// Playback status reported by soloist.
///
/// TODO: decide how unknown statuses should be handled (e.g. an
/// `#[serde(other)]` fallback variant) once state mapping is implemented.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackStateStatus {
    /// Playback is active.
    Playing,
    /// Playback is paused.
    Paused,
    /// The client is buffering.
    Buffering,
    /// No active playback.
    Idle,
}

/// The item currently selected for playback.
#[derive(Debug, Deserialize)]
pub struct PlaybackStateItem {
    /// Spotify URI of the track (e.g. `spotify:track:...`).
    pub uri: String,
    /// Decorations attached to the track entity.
    pub decorations: Decorations,
}

/// Decorations attached to a track entity.
#[derive(Debug, Deserialize)]
pub struct Decorations {
    /// Human-readable identity.
    pub identity: DecorationsIdentity,
    /// Cover images for the track.
    pub visual_identity: Option<VisualIdentity>,
    /// The containing album, when known.
    pub parent: Option<Parent>,
    /// The track's artists.
    pub creators: Vec<ItemCreator>,
    /// Playback metadata.
    pub playback: ItemPlayback,
}

/// Human-readable identity of an entity.
#[derive(Debug, Deserialize)]
pub struct DecorationsIdentity {
    /// Display name.
    pub name: String,
}

/// Cover images attached to a track.
#[derive(Debug, Deserialize)]
pub struct VisualIdentity {
    /// Available cover images, smallest to largest.
    #[serde(default)]
    pub cover: Vec<CoverImage>,
}

/// A single cover image.
#[derive(Debug, Deserialize)]
pub struct CoverImage {
    /// Image URL.
    pub url: String,
    /// Size label (e.g. `small`, `default`, `large`, `xlarge`).
    pub size: Option<String>,
}

/// The entity containing a track (usually an album).
#[derive(Debug, Deserialize)]
pub struct Parent {
    /// The backing entity.
    pub entity: ParentEntity,
}

/// The entity behind a track's parent.
#[derive(Debug, Deserialize)]
pub struct ParentEntity {
    /// Decorations attached to the parent entity.
    pub decorations: ParentEntityDecorations,
}

/// Decorations on a parent entity.
#[derive(Debug, Deserialize)]
pub struct ParentEntityDecorations {
    /// Human-readable identity (the album name).
    pub identity: DecorationsIdentity,
}

/// A creator (artist) of a track.
#[derive(Debug, Deserialize)]
pub struct ItemCreator {
    /// The backing entity.
    pub entity: ItemCreatorEntity,
}

/// The entity behind a creator entry.
#[derive(Debug, Deserialize)]
pub struct ItemCreatorEntity {
    /// Decorations attached to the creator entity.
    pub decorations: CreatorEntityDecorations,
}

/// Decorations on a creator entity.
#[derive(Debug, Deserialize)]
pub struct CreatorEntityDecorations {
    /// Human-readable identity.
    pub identity: DecorationsIdentity,
}

/// Playback information attached to a track.
#[derive(Debug, Deserialize)]
pub struct ItemPlayback {
    /// Track length in milliseconds.
    pub duration_ms: i64,
}

/// The current playback position.
#[derive(Debug, Deserialize)]
pub struct PlaybackStatePosition {
    /// Playback position in milliseconds.
    pub position_ms: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deserializes_correctly() {
        let line = r#"{"type":"playback_state","status":"paused","item":{"uri":"spotify:track:aaaaaaaaaaaaaaaaaaaaaa","entity_type":"track","decorations":{"identity":{"name":"Track Name"},"visual_identity":{"cover":[{"url":"https://example.com/cover-small.jpg","size":"small"},{"url":"https://example.com/cover-default.jpg","size":"default"},{"url":"https://example.com/cover-large.jpg","size":"large"},{"url":"https://example.com/cover-xlarge.jpg","size":"xlarge"}]},"parent":{"entity":{"uri":"spotify:album:bbbbbbbbbbbbbbbbbbbbbb","entity_type":"album","decorations":{"identity":{"name":"Album Name"}}}},"creators":[{"entity":{"uri":"spotify:artist:cccccccccccccccccccc","entity_type":"artist","decorations":{"identity":{"name":"Artist Name"}}}}],"playback":{"duration_ms":192000,"content_ratings":[]}}},"context":{"uri":"spotify:playlist:dddddddddddddddddddddd","entity_type":"playlist","decorations":{"identity":{"name":"Playlist Name"}}},"position":{"position_ms":2716,"timestamp_ms":1700000000000,"speed":0},"volume":40,"is_active":false,"options":{"shuffle":true,"repeat":"off","playback_speed":1,"modes":{"context_enhancement":"NONE"}},"available_actions":{"add_to_queue":{},"play":{},"seek":{},"seek_backward":{"step_ms":15000},"seek_forward":{"step_ms":15000},"set_repeat":{},"shuffle":{},"skip_next":{},"skip_prev":{}}}
"#;

        let msg: WsMessage = serde_json::from_str(line).unwrap();
        let WsMessage::PlaybackState { item, .. } = msg else {
            return;
        };

        assert_eq!(item.uri, "spotify:track:aaaaaaaaaaaaaaaaaaaaaa");
        assert_eq!(item.decorations.identity.name, "Track Name");
        assert_eq!(
            item.decorations
                .parent
                .as_ref()
                .map(|p| p.entity.decorations.identity.name.as_str()),
            Some("Album Name")
        );
        assert_eq!(
            item.decorations
                .visual_identity
                .as_ref()
                .map(|v| v.cover.len()),
            Some(4)
        );
    }

    #[test]
    fn deserializes_idle_status() {
        let line = r#"{"type":"playback_state","status":"idle","item":{"uri":"","decorations":{"identity":{"name":""},"creators":[],"playback":{"duration_ms":0}}},"position":{"position_ms":0}}"#;

        let msg: WsMessage = serde_json::from_str(line).unwrap();
        let WsMessage::PlaybackState { status, .. } = msg else {
            return;
        };

        assert!(matches!(status, PlaybackStateStatus::Idle));
    }

    #[test]
    fn deserializes_command_result() {
        let msg: WsMessage =
            serde_json::from_str(r#"{"type":"command_result","command":"pause"}"#).unwrap();

        assert!(matches!(msg, WsMessage::CommandResult { command } if command == "pause"));
    }

    #[test]
    fn deserializes_error() {
        let msg: WsMessage =
            serde_json::from_str(r#"{"type":"error","message":"command requires authentication"}"#)
                .unwrap();

        assert!(
            matches!(msg, WsMessage::Error { message } if message == "command requires authentication")
        );
    }
}
