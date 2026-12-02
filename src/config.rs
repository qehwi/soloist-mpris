//! Runtime configuration, parsed from CLI flags and environment variables.

use std::{env, path::PathBuf};

use clap::Parser;

/// Runtime configuration for the daemon.
///
/// Each field can be set via a `--flag` or its corresponding `SOLOIST_*`
/// environment variable; the flag takes precedence.
#[derive(Debug, Clone, Parser)]
#[command(
    name = "soloist-mpris",
    version,
    about = "MPRIS D-Bus server exposing soloist to the desktop"
)]
pub struct Config {
    /// Spotify Connect device name (passed to `soloist -n`).
    #[arg(long, env = "SOLOIST_DEVICE_NAME")]
    pub device_name: String,

    /// Spotify Connect API key. Optional — it can instead be stored in
    /// `soloist` via `soloist setup-api-key`, in which case this stays unset.
    #[arg(long, env = "SOLOIST_KEY", hide_env_values = true)]
    pub key: Option<String>,

    /// Path or name of the `soloist` binary.
    #[arg(long, env = "SOLOIST_BINARY", default_value = "soloist")]
    pub soloist_binary: String,

    /// Address the soloist WebSocket server binds to.
    #[arg(long, env = "SOLOIST_WS_ADDR", default_value = "127.0.0.1")]
    pub ws_addr: String,

    /// Port the soloist WebSocket server binds to.
    #[arg(long, env = "SOLOIST_WS_PORT", default_value_t = 3123)]
    pub ws_port: u16,

    /// MPRIS player name — the suffix appended to `org.mpris.MediaPlayer2.`.
    #[arg(long, env = "SOLOIST_BUS_NAME", default_value = "soloist-mpris")]
    pub bus_name: String,

    /// Minimum AI rating (`1..=5`) that triggers a skip; `0` disables the filter.
    #[arg(
        long,
        env = "SOLOIST_AI_FILTER",
        default_value_t = 3,
        value_parser = clap::value_parser!(u8).range(0..=5)
    )]
    pub ai_filter: u8,

    /// Whether a Deezer AI label forces a skip regardless of rating.
    #[arg(
        long,
        env = "SOLOIST_AI_DEEZER",
        default_value_t = true,
        value_parser = clap::builder::BoolishValueParser::new(),
        action = clap::ArgAction::Set
    )]
    pub ai_deezer: bool,

    /// URL of the Zoundhub artist dataset.
    #[arg(
        long,
        env = "SOLOIST_AI_FILTER_URL",
        default_value = "https://zoundhub.com/data/artists-all.json"
    )]
    pub ai_filter_url: String,
}

impl Config {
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
