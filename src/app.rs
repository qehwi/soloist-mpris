//! Application wiring: ties configuration, the MPRIS server, and the soloist
//! child process together.

use std::time::Duration;

use mpris_server::{Metadata, Player, Time};
use tokio::sync::{mpsc, watch};
use tracing::{debug, info, warn};

use crate::{
    aifilter::{self, AiFilter},
    config::Config,
    error::Error,
    mpris, soloist,
    state::{PlaybackStatus, PlayerState},
    ws::command::Command,
};

/// Run the daemon until it is shut down.
///
/// # Errors
///
/// Returns an error if MPRIS setup or soloist startup fails.
//
// NOTE: `mpris_server::Player` is `!Send` (it is `Rc`-backed), so the player
// and its updater must stay on the `LocalSet` driven by `main`.
#[allow(clippy::future_not_send)]
pub async fn run(config: Config) -> Result<(), Error> {
    let (watch_tx, watch_rx) = watch::channel(PlayerState::default());
    let (command_tx, command_rx) = mpsc::channel::<Command>(16);

    let mut child = soloist::spawn(&config)?;
    let stdout = child.stdout.take().ok_or(Error::StdoutUnavailable)?;
    soloist::spawn_stdout_logger(stdout);

    let ai_filter = build_ai_filter(&config).await;
    soloist::spawn_ws_session(&config, watch_tx, ai_filter, command_rx);

    let player = mpris::build(&config, command_tx).await?;
    info!("MPRIS server initialized");

    tokio::task::spawn_local(async move {
        tokio::select! {
            result = player.run() => {
                info!("MPRIS server stopped: {result:?}");
            }
            () = update_player_loop(&player, watch_rx) => {
                debug!("state updater stopped");
            }
        }
    });

    wait_for_shutdown().await;

    let _ = child.start_kill();
    let _ = child.wait().await;
    info!("soloist child stopped");

    Ok(())
}

/// Wait for Ctrl-C (SIGINT) or SIGTERM.
async fn wait_for_shutdown() {
    let ctrl_c = tokio::signal::ctrl_c();

    #[cfg(unix)]
    {
        if let Ok(mut terminate) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            tokio::select! {
                _ = ctrl_c => {},
                _ = terminate.recv() => {},
            }
            return;
        }
    }

    let _ = ctrl_c.await;
}

/// Load the AI filter unless it is disabled (`ai_filter == 0`).
///
/// Disabled (or failed) loading yields `None`, so the dataset is never held
/// in memory and the WebSocket session simply skips the filter step.
async fn build_ai_filter(config: &Config) -> Option<AiFilter> {
    if config.ai_filter == 0 {
        return None;
    }

    let cache_path = config.ai_filter_cache_path();
    match tokio::time::timeout(
        Duration::from_secs(10),
        aifilter::load(&config.ai_filter_url, &cache_path),
    )
    .await
    {
        Ok(Ok(artists)) => Some(AiFilter::new(artists, config.ai_filter, config.ai_deezer)),
        Ok(Err(err)) => {
            warn!("AI filter unavailable, continuing without it: {err}");
            None
        }
        Err(_) => {
            warn!("AI filter dataset load timed out, continuing without it");
            None
        }
    }
}

/// Apply `watch`-channel updates to the MPRIS player.
#[allow(clippy::future_not_send)] // intentionally `!Send`: runs on the `LocalSet`
async fn update_player_loop(player: &Player, mut rx: watch::Receiver<PlayerState>) {
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            _ = tick.tick() => {
                let state = rx.borrow();
                if state.status == PlaybackStatus::Playing {
                    player.set_position(Time::from_millis(state.position_ms()));
                }
            }
            changed = rx.changed() => {
                if changed.is_err() {
                    debug!("watch_rx dropped");
                    break;
                }

                let val = rx.borrow_and_update();
                debug!("applying new state to mpris player {val:#?}");

                if let Err(err) = player.set_playback_status(val.status.into()).await {
                    debug!("set_playback_status failed: {err}");
                }
                if let Err(err) = player.set_metadata(Metadata::from(val.track.clone())).await {
                    debug!("set_metadata failed: {err}");
                }
                player.set_position(Time::from_millis(val.position_ms()));
                if let Err(err) = player.set_shuffle(val.shuffle).await {
                    debug!("set_shuffle failed: {err}");
                }
                if let Err(err) = player.set_volume(val.volume).await {
                    debug!("set_volume failed: {err}");
                }
                if let Err(err) = player.set_loop_status(val.repeat.into()).await {
                    debug!("set_loop_status failed: {err}");
                }

                drop(val);
            }
        }
    }
}
