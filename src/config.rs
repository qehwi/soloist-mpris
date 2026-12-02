//! Runtime configuration, loaded from environment variables.

use std::{env, path::PathBuf};

use thiserror::Error;
use tracing::warn;

/// Errors that can occur while loading configuration.
#[derive(Debug, Error)]
pub enum ConfigError {
    /// A required environment variable was not set.
    #[error("missing required environment variable `{0}`")]
    Missing(&'static str),

    /// An environment variable was set to an invalid value.
    #[error("invalid value for `{var}`: `{value}`")]
    InvalidValue {
        /// The environment variable name.
        var: &'static str,
        /// The invalid value that was set.
        value: String,
    },
}

/// Runtime configuration for the daemon.
///
/// TODO: replace the hand-rolled loader with `clap` (CLI flags plus env
/// fallback) once the configuration surface stabilizes.
#[derive(Debug, Clone)]
pub struct Config {
    /// Spotify Connect device name (passed to `soloist -n`).
    pub device_name: String,
    /// Spotify Connect key (passed to `soloist -k`).
    pub key: String,
    /// Path or name of the `soloist` binary.
    pub soloist_binary: String,
    /// Address the soloist WebSocket server binds to.
    pub ws_addr: String,
    /// Port the soloist WebSocket server binds to.
    pub ws_port: u16,
    /// MPRIS player name — the suffix `mpris-server` appends to
    /// `org.mpris.MediaPlayer2.` to form the D-Bus well-known name.
    pub bus_name: String,
    /// Minimum AI rating (`1..=5`) that triggers a skip. `0` disables the
    /// filter entirely (no dataset is downloaded or loaded). Defaults to `3`.
    pub ai_filter: u8,
    /// Whether a Deezer AI label (`deezer == true`) forces a skip. Defaults to `true`.
    pub ai_deezer: bool,
    /// URL of the Zoundhub artist dataset (a JSON array of artist records).
    pub ai_filter_url: String,
}

impl Config {
    /// Load configuration from environment variables.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::Missing`] if a required variable is unset.
    pub fn from_env() -> Result<Self, ConfigError> {
        Ok(Self {
            device_name: required("SOLOIST_DEVICE_NAME")?,
            key: required("SOLOIST_KEY")?,
            soloist_binary: env::var("SOLOIST_BINARY").unwrap_or_else(|_| "soloist".to_owned()),
            ws_addr: env::var("SOLOIST_WS_ADDR").unwrap_or_else(|_| "127.0.0.1".to_owned()),
            ws_port: parse_ws_port()?,
            bus_name: env::var("SOLOIST_BUS_NAME").unwrap_or_else(|_| "soloist-mpris".to_owned()),
            ai_filter: parse_ai_filter(),
            ai_deezer: parse_ai_deezer(),
            ai_filter_url: env::var("SOLOIST_AI_FILTER_URL")
                .unwrap_or_else(|_| "https://zoundhub.com/data/artists-all.json".to_owned()),
        })
    }

    /// Filesystem path used to cache the AI artist dataset.
    ///
    /// Resolves to `$XDG_CACHE_HOME/soloist-mpris/artists-all.json` (or
    /// `~/.cache/soloist-mpris/artists-all.json` when `XDG_CACHE_HOME` is
    /// unset), falling back to the system temp directory.
    #[must_use]
    pub fn ai_filter_cache_path(&self) -> PathBuf {
        let base = env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
            .unwrap_or_else(env::temp_dir);
        base.join("soloist-mpris").join("artists-all.json")
    }
}

fn parse_ws_port() -> Result<u16, ConfigError> {
    let raw = env::var("SOLOIST_WS_PORT").unwrap_or_else(|_| "3123".to_owned());
    raw.parse::<u16>().map_err(|_| ConfigError::InvalidValue {
        var: "SOLOIST_WS_PORT",
        value: raw,
    })
}

fn parse_ai_filter() -> u8 {
    env::var("SOLOIST_AI_FILTER").map_or(3, |raw| {
        raw.parse::<u8>()
            .ok()
            .filter(|value| *value <= 5)
            .unwrap_or_else(|| {
                warn!("invalid SOLOIST_AI_FILTER value {raw:?}, defaulting to 3");
                3
            })
    })
}

fn parse_ai_deezer() -> bool {
    env::var("SOLOIST_AI_DEEZER").map_or(true, |raw| match raw.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => true,
        "0" | "false" | "no" | "off" => false,
        _ => {
            warn!("invalid SOLOIST_AI_DEEZER value {raw:?}, defaulting to true");
            true
        }
    })
}

fn required(name: &'static str) -> Result<String, ConfigError> {
    env::var(name).map_err(|_| ConfigError::Missing(name))
}
