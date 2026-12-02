//! MPRIS server setup and control callbacks.

use mpris_server::{
    LoopStatus, PlaybackStatus,
    PlaybackStatus::{Paused, Playing, Stopped},
    Player,
};
use tracing::debug;

use crate::{
    config::Config,
    error::Error,
    state,
    ws::command::{Command, CommandSender},
};

impl From<state::PlaybackStatus> for PlaybackStatus {
    fn from(value: state::PlaybackStatus) -> Self {
        match value {
            state::PlaybackStatus::Playing => Self::Playing,
            state::PlaybackStatus::Paused => Self::Paused,
            state::PlaybackStatus::Stopped => Self::Stopped,
        }
    }
}

impl From<state::Repeat> for LoopStatus {
    fn from(value: state::Repeat) -> Self {
        match value {
            state::Repeat::None => Self::None,
            state::Repeat::Track => Self::Track,
            state::Repeat::Playlist => Self::Playlist,
        }
    }
}

/// Build the MPRIS [`Player`] and register its control callbacks.
///
/// # Errors
///
/// Returns an error if the D-Bus connection or player setup fails.
//
// NOTE: the returned future is `!Send` because [`Player`] is `Rc`-backed.
#[allow(clippy::future_not_send)]
pub async fn build(config: &Config, commands: CommandSender) -> Result<Player, Error> {
    let player = Player::builder(config.bus_name.as_str())
        .can_play(true)
        .can_pause(true)
        .can_go_next(true)
        .can_go_previous(true)
        .identity("Soloist")
        .build()
        .await?;

    register_controls(&player, commands);

    Ok(player)
}

fn register_controls(player: &Player, commands: CommandSender) {
    player.connect_play_pause({
        let commands = commands.clone();
        move |player| {
            debug!("Play/Pause called");
            let command = match player.playback_status() {
                Playing => Command::Pause,
                Stopped | Paused => Command::Play,
            };
            let _ = commands.send(command);
        }
    });

    player.connect_next({
        let commands = commands.clone();
        move |_player| {
            debug!("Next called");
            let _ = commands.send(Command::SkipNext);
        }
    });

    player.connect_previous(move |_player| {
        debug!("Previous called");
        let _ = commands.send(Command::SkipPrev);
    });
}
