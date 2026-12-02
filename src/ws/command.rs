//! Outbound WebSocket commands sent to the `soloist` control socket.

use serde::Serialize;
use tokio::sync::mpsc::UnboundedSender;

/// Control commands the daemon can send to `soloist`.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum Command {
    /// Resume playback.
    Play,
    /// Pause playback.
    Pause,
    /// Skip to the next track.
    SkipNext,
    /// Skip to the previous track.
    SkipPrev,
    /// Seek to an absolute position.
    Seek {
        /// Position in milliseconds.
        position_ms: u64,
    },
    /// Set the volume.
    SetVolume {
        /// Volume percentage (0–100).
        volume: u8,
    },
    /// Enable or disable shuffle.
    SetShuffle {
        /// Whether shuffle is enabled.
        enabled: bool,
    },
    /// Enable or disable context/playlist repeat.
    SetRepeatContext {
        /// Whether context repeat is enabled.
        enabled: bool,
    },
    /// Enable or disable track repeat.
    SetRepeatTrack {
        /// Whether track repeat is enabled.
        enabled: bool,
    },
}

/// Message envelope for the WebSocket command protocol.
#[derive(Serialize)]
struct CommandMessage {
    #[serde(rename = "type")]
    kind: &'static str,
    #[serde(flatten)]
    command: Command,
}

/// Sender handle used by MPRIS callbacks to issue commands.
pub type CommandSender = UnboundedSender<Command>;

impl Command {
    /// Serialize this command into a JSON text frame body.
    ///
    /// # Errors
    ///
    /// Returns a `serde_json::Error` if serialization fails, which cannot
    /// happen for these fixed-shape commands.
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(&CommandMessage {
            kind: "command",
            command: self.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_commands() {
        assert_eq!(
            Command::Play.to_json().unwrap(),
            r#"{"type":"command","command":"play"}"#
        );
        assert_eq!(
            Command::Pause.to_json().unwrap(),
            r#"{"type":"command","command":"pause"}"#
        );
        assert_eq!(
            Command::SkipNext.to_json().unwrap(),
            r#"{"type":"command","command":"skip_next"}"#
        );
        assert_eq!(
            Command::SkipPrev.to_json().unwrap(),
            r#"{"type":"command","command":"skip_prev"}"#
        );
    }

    #[test]
    fn serializes_field_commands() {
        assert_eq!(
            Command::Seek { position_ms: 30000 }.to_json().unwrap(),
            r#"{"type":"command","command":"seek","position_ms":30000}"#
        );
        assert_eq!(
            Command::SetVolume { volume: 50 }.to_json().unwrap(),
            r#"{"type":"command","command":"set_volume","volume":50}"#
        );
        assert_eq!(
            Command::SetShuffle { enabled: true }.to_json().unwrap(),
            r#"{"type":"command","command":"set_shuffle","enabled":true}"#
        );
        assert_eq!(
            Command::SetRepeatContext { enabled: true }
                .to_json()
                .unwrap(),
            r#"{"type":"command","command":"set_repeat_context","enabled":true}"#
        );
        assert_eq!(
            Command::SetRepeatTrack { enabled: true }.to_json().unwrap(),
            r#"{"type":"command","command":"set_repeat_track","enabled":true}"#
        );
    }
}
