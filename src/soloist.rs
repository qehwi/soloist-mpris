//! Management of the `soloist` child process and its WebSocket stream.

use std::process::Stdio;

use futures_util::{Sink, SinkExt, StreamExt};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::{Child, ChildStdout, Command},
    sync::{mpsc::UnboundedReceiver, watch},
    time::{Duration, Instant},
};
use tokio_tungstenite::{connect_async, tungstenite};
use tracing::{debug, error, info, warn};

use crate::{
    aifilter::{AiFilter, Verdict},
    config::Config,
    error::Error,
    state::PlayerState,
    ws::{command::Command as WsCommand, message::WsMessage, parse::parse_ws_line},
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
pub fn spawn_stdout_logger(stdout: ChildStdout) {
    tokio::spawn(async move {
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            info!("Soloist: {line}");
        }
    });
}

/// Maintain a WebSocket session with the child: apply inbound messages to
/// [`PlayerState`], forward control commands, and run AI-filter skips.
pub fn spawn_ws_session(
    config: &Config,
    mpris_watcher: watch::Sender<PlayerState>,
    ai_filter: Option<AiFilter>,
    mut command_rx: UnboundedReceiver<WsCommand>,
) {
    let ws_url = format!("ws://{}:{}", config.ws_addr, config.ws_port);

    tokio::spawn(async move {
        let Some(deadline) = Instant::now().checked_add(Duration::from_secs(30)) else {
            error!("failed to compute WebSocket retry deadline");
            return;
        };
        let (ws, _) = loop {
            match connect_async(&ws_url).await {
                Ok(ws) => break ws,
                Err(err) => {
                    if Instant::now() >= deadline {
                        error!("failed to connect to soloist WebSocket within 30s: {err}");
                        return;
                    }
                    debug!("WebSocket connect failed ({err}), retrying in 1s");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            }
        };

        let (mut sink, mut stream) = ws.split();
        let mut state = PlayerState::default();
        let mut ai_filter = ai_filter;
        let mut current_track = String::new();

        loop {
            tokio::select! {
                incoming = stream.next() => {
                    let Some(incoming) = incoming else {
                        debug!("soloist WebSocket closed");
                        break;
                    };

                    match incoming {
                        Ok(tungstenite::Message::Text(text)) => {
                            match parse_ws_line(text.as_str()) {
                                Ok(WsMessage::CommandResult { command }) => {
                                    debug!("soloist accepted command: {command}");
                                }
                                Ok(WsMessage::Error { message }) => {
                                    warn!("soloist error: {message}");
                                }
                                Ok(ws_msg) => {
                                    state.apply(ws_msg);
                                    if let Some(command) =
                                        maybe_skip(&mut ai_filter, &mut current_track, &state)
                                    {
                                        send_command(&mut sink, &command).await;
                                    }
                                    mpris_watcher.send_replace(state.clone());
                                }
                                Err(e) => error!("parse error {e}"),
                            }
                        }
                        Ok(_) => {}
                        Err(e) => error!("{e}"),
                    }
                }
                command = command_rx.recv() => {
                    let Some(command) = command else {
                        break;
                    };
                    send_command(&mut sink, &command).await;
                }
            }
        }
    });
}

/// Evaluate the current track against the AI filter (once per track id) and
/// return the skip command when it is flagged.
fn maybe_skip(
    ai_filter: &mut Option<AiFilter>,
    current_track: &mut String,
    state: &PlayerState,
) -> Option<WsCommand> {
    let filter = ai_filter.as_mut()?;

    if *current_track == state.track.uri {
        return None;
    }
    current_track.clone_from(&state.track.uri);

    if filter.evaluate(&state.track.uri, &state.track.artists) == Verdict::Skip {
        debug!("AI filter skipping {}", state.track.uri);
        Some(WsCommand::SkipNext)
    } else {
        None
    }
}

/// Serialize a command and send it over the WebSocket sink.
async fn send_command<S>(sink: &mut S, command: &WsCommand)
where
    S: Sink<tungstenite::Message, Error = tungstenite::Error> + Unpin,
{
    match command.to_json() {
        Ok(json) => {
            if let Err(e) = sink.send(tungstenite::Message::Text(json.into())).await {
                error!("failed to send command: {e}");
            }
        }
        Err(e) => error!("failed to serialize command: {e}"),
    }
}
