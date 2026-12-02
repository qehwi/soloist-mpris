# soloist-mpris

An [MPRIS] D-Bus server that exposes Spotify's headless client (`soloist`) to
the desktop, so desktop media controllers (e.g. `playerctl`, shell widgets) can
see and control playback.

> **Status:** functional. Playback sync, live position tracking, full metadata
> (title, artists, album, cover art, length, volume, shuffle, repeat), and the
> control surface (play/pause, next/previous, seek, volume, shuffle, repeat)
> all run over soloist's WebSocket API.

[MPRIS]: https://specifications.freedesktop.org/mpris-spec/latest/
[Zoundhub]: https://zoundhub.com/

## Prerequisites

- `soloist` on `PATH`.
- A Spotify Connect device name.
- A Spotify key — either via `SOLOIST_KEY`, or stored in `soloist` itself with
  `soloist setup-api-key` (recommended; the key then never passes through this wrapper).
- A D-Bus session bus.

## Configuration

Configured via environment variables:

- `SOLOIST_DEVICE_NAME` (required) — Spotify Connect device name.
- `SOLOIST_KEY` (optional) — Spotify Connect API key. If unset, `soloist` must
  have its key configured via `soloist setup-api-key`.
- `SOLOIST_BINARY` (default `soloist`) — path to the `soloist` binary.
- `SOLOIST_WS_ADDR` (default `127.0.0.1`) — address the control WebSocket binds to.
- `SOLOIST_WS_PORT` (default `3123`) — port the control WebSocket binds to.
- `SOLOIST_BUS_NAME` (default `soloist-mpris`) — MPRIS player name.
- `SOLOIST_AI_FILTER` (default `3`) — minimum [Zoundhub] AI rating (`1`–`5`) that
  triggers a skip; `0` disables the filter entirely (no dataset is loaded).
- `SOLOIST_AI_DEEZER` (default `true`) — when enabled, a Deezer AI label forces a
  skip regardless of rating. Accepts `true`/`false`, `1`/`0`, `yes`/`no`, `on`/`off`.
- `SOLOIST_AI_FILTER_URL` (default `https://zoundhub.com/data/artists-all.json`) —
  dataset endpoint, cached to `$XDG_CACHE_HOME/soloist-mpris/artists-all.json` for a day.

Every variable above also has a matching `--flag` (`--device-name`, `--key`, etc.);
flags take precedence over the environment. Run `soloist-mpris --help` for the full
list.

Prefer `soloist setup-api-key` (or, if you must pass it here, `SOLOIST_KEY` in a
`0600` systemd `EnvironmentFile=`) over `--key` so the key doesn't end up in your
shell history.

## AI filter

`soloist-mpris` can skip tracks by AI-generated artists using [Zoundhub]'s public
artist dataset. Zoundhub rates each artist `1`–`5` (`5` = many hallmarks of
AI-generated music) and flags Deezer AI labels. A track is skipped once per
playback when any of its artists meets the configured threshold.

## Usage

```console
# One-time: store the Spotify key in soloist (then SOLOIST_KEY is not needed)
soloist setup-api-key

export SOLOIST_DEVICE_NAME="..."
cargo run
```

Then control playback from any MPRIS client:

```console
playerctl --player soloist-mpris play-pause
```

## Architecture

```text
soloist (child process)
  ├─ stdout -> tracing logs
  ├─ WebSocket -> ws::parse -> PlayerState -> MPRIS Player -> D-Bus
  └─ WebSocket commands <- MPRIS action callbacks + AI-filter skips
```

- `src/main.rs` — entry point: tracing setup, config loading, `LocalSet` driver.
- `src/lib.rs` — crate root exposing the modules.
- `src/config.rs` — environment configuration.
- `src/aifilter.rs` — Zoundhub dataset download/cache and AI skip policy.
- `src/state.rs` — shared playback state and position interpolation.
- `src/soloist.rs` — `soloist` child-process and WebSocket lifecycle.
- `src/mpris.rs` — MPRIS server setup and control callbacks.
- `src/app.rs` — wiring/entry orchestration.
- `src/ws/` — WebSocket wire types, command encoding, and parsing.
- `src/error.rs` — top-level error type.

## License

Everything in this repository is licensed under the MIT license.
