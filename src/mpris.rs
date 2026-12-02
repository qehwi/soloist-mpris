//! MPRIS server setup and control callbacks.

use mpris_server::{
    LoopStatus, PlaybackStatus,
    PlaybackStatus::{Paused, Playing, Stopped},
    Player,
};
use tracing::{debug, warn};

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
        .can_seek(true)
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
            send_command(&commands, command);
        }
    });

    player.connect_next({
        let commands = commands.clone();
        move |_player| {
            debug!("Next called");
            send_command(&commands, Command::SkipNext);
        }
    });

    player.connect_previous({
        let commands = commands.clone();
        move |_player| {
            debug!("Previous called");
            send_command(&commands, Command::SkipPrev);
        }
    });

    player.connect_seek({
        let commands = commands.clone();
        move |player, offset| {
            let target_ms = player
                .position()
                .as_millis()
                .saturating_add(offset.as_millis());
            let position_ms = u64::try_from(target_ms).unwrap_or(0);
            debug!(
                "Seek called: +{}ms -> {}ms",
                offset.as_millis(),
                position_ms
            );
            send_command(&commands, Command::Seek { position_ms });
        }
    });

    player.connect_set_volume({
        let commands = commands.clone();
        move |_player, volume| {
            debug!("Set volume called: {volume}");
            send_command(
                &commands,
                Command::SetVolume {
                    volume: volume_percent(volume),
                },
            );
        }
    });

    player.connect_set_shuffle({
        let commands = commands.clone();
        move |_player, enabled| {
            debug!("Set shuffle called: {enabled}");
            send_command(&commands, Command::SetShuffle { enabled });
        }
    });

    player.connect_set_loop_status(move |_player, status| {
        debug!("Set loop status called: {status}");
        match status {
            LoopStatus::None => {
                send_command(&commands, Command::SetRepeatTrack { enabled: false });
                send_command(&commands, Command::SetRepeatContext { enabled: false });
            }
            LoopStatus::Playlist => {
                send_command(&commands, Command::SetRepeatTrack { enabled: false });
                send_command(&commands, Command::SetRepeatContext { enabled: true });
            }
            LoopStatus::Track => {
                send_command(&commands, Command::SetRepeatContext { enabled: false });
                send_command(&commands, Command::SetRepeatTrack { enabled: true });
            }
        }
    });
}

/// Send a command, dropping it (with a warning) if the channel is full.
fn send_command(commands: &CommandSender, command: Command) {
    if let Err(err) = commands.try_send(command) {
        warn!("command channel full, dropping command: {err:?}");
    }
}

/// Convert an MPRIS volume (`0.0..=1.0`) to a soloist percentage (`0..=100`).
#[allow(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn volume_percent(volume: f64) -> u8 {
    (volume * 100.0).round().clamp(0.0, 100.0) as u8
}
