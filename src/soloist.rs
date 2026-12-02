//! Management of the `soloist` child process and its WebSocket stream.

use std::{process::Stdio, sync::Arc};

use futures_util::StreamExt;
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::{Child, ChildStdout, Command},
    sync::{Notify, watch},
};
use tokio_tungstenite::{connect_async, tungstenite};
use tracing::{debug, error, info};

use crate::{
    aifilter::{AiFilter, Verdict},
    config::Config,
    error::Error,
    state::PlayerState,
    ws::parse::parse_ws_line,
};

/// Spawn the `soloist` child process and expose its control WebSocket.
///
/// # Errors
///
/// Returns an error if the child process cannot be spawned.
pub fn spawn(config: &Config) -> Result<Child, Error> {
    let ws_bind = format!("{}:{}", config.ws_addr, config.ws_port);

    let mut command = Command::new(config.soloist_binary.as_str());
    command.args([
        "--device-name",
        config.device_name.as_str(),
        "--ws",
        ws_bind.as_str(),
    ]);
    if let Some(key) = &config.key {
        command.arg("--api-key").arg(key.as_str());
    }

    let child = command.stdout(Stdio::piped()).spawn()?;

    info!("Soloist child spawned");
    Ok(child)
}

/// Forward the child's stdout to the tracing log.
///
pub fn spawn_stdout_logger(stdout: ChildStdout, soloist_rdy: Arc<Notify>) {
    tokio::spawn(async move {
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            info!("Soloist: {line}");
            if line.contains("running") {
                soloist_rdy.notify_one();
            }
        }
    });
}

/// Connect to the child's WebSocket, apply messages to [`PlayerState`], and
/// ask the AI filter to skip flagged tracks.
///
pub fn spawn_ws_reader(
    config: &Config,
    soloist_rdy: Arc<Notify>,
    mpris_watcher: watch::Sender<PlayerState>,
    ai_filter: Option<AiFilter>,
) {
    let ws_url = format!("ws://{}:{}", config.ws_addr, config.ws_port);
    let binary = config.soloist_binary.clone();

    tokio::spawn(async move {
        soloist_rdy.notified().await;

        let Ok((mut ws, _)) = connect_async(&ws_url).await else {
            error!("Failed to establish ws connection");
            return;
        };

        let mut state = PlayerState::default();
        let mut ai_filter = ai_filter;
        let mut current_track = String::new();

        while let Some(input) = ws.next().await {
            match input {
                Ok(msg) => {
                    if let tungstenite::Message::Text(t) = msg {
                        match parse_ws_line(t.as_str()) {
                            Ok(ws_msg) => {
                                debug!("Parse success {ws_msg:#?}");
                                state.apply(ws_msg);
                                maybe_skip(&mut ai_filter, &mut current_track, &state, &binary);
                                mpris_watcher.send_replace(state.clone());
                            }
                            Err(e) => error!("parse error {e}"),
                        }
                    }
                }
                Err(e) => error!("{e}"),
            }
        }
    });
}

/// Evaluate the current track against the AI filter (once per track id) and
/// issue a `next` when it is flagged.
fn maybe_skip(
    ai_filter: &mut Option<AiFilter>,
    current_track: &mut String,
    state: &PlayerState,
    binary: &str,
) {
    let Some(filter) = ai_filter.as_mut() else {
        return;
    };

    if *current_track == state.track.uri {
        return;
    }
    current_track.clone_from(&state.track.uri);

    if filter.evaluate(&state.track.uri, &state.track.artists) == Verdict::Skip {
        debug!("AI filter skipping {}", state.track.uri);
        spawn_ctl(binary, "next");
    }
}

/// Run a `soloist ctl <cmd>` command in a detached task.
pub fn spawn_ctl(binary: &str, cmd: &str) {
    let binary = binary.to_owned();
    let cmd = cmd.to_owned();
    tokio::spawn(async move {
        let _ = tokio::process::Command::new(binary)
            .args(["ctl", &cmd])
            .status()
            .await;
    });
}
