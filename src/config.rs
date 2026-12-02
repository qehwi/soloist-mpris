//! Runtime configuration, parsed from CLI flags and environment variables.

use std::{env, fmt, path::PathBuf};

use clap::Parser;

/// Runtime configuration for the daemon.
///
/// Each field can be set via a `--flag` or its corresponding `SOLOIST_*`
/// environment variable; the flag takes precedence.
#[derive(Clone, Parser)]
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

impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("device_name", &self.device_name)
            .field("key", &Redacted(self.key.as_deref()))
            .field("soloist_binary", &self.soloist_binary)
            .field("ws_addr", &self.ws_addr)
            .field("ws_port", &self.ws_port)
            .field("bus_name", &self.bus_name)
            .field("ai_filter", &self.ai_filter)
            .field("ai_deezer", &self.ai_deezer)
            .field("ai_filter_url", &self.ai_filter_url)
            .finish()
    }
}

/// Redacts the wrapped value in `Debug` output.
struct Redacted<'a>(Option<&'a str>);

impl fmt::Debug for Redacted<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(_) => f.write_str("Some(\"<redacted>\")"),
            None => f.write_str("None"),
        }
    }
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
