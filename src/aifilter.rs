//! AI-generated-artist filtering.
//!
//! The Zoundhub API publishes the full artist dataset as a single JSON file
//! ([`ZoundhubArtist`] records). [`load`] fetches that file and caches it on
//! disk for a day; [`AiFilter`] then holds the data in memory and decides
//! whether a track should be skipped because one of its artists may be
//! AI-generated.

use std::{
    collections::{HashMap, HashSet},
    fs,
    io::ErrorKind,
    path::Path,
    time::{Duration, SystemTime},
};

use serde::Deserialize;
use serde_json::Value;
use tracing::warn;

use crate::error::Error;

/// How long a cached dataset is considered fresh before refetching.
const CACHE_TTL: Duration = Duration::from_hours(24);

/// The outcome of evaluating a track against the filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Keep the track playing.
    Allow,
    /// Skip the track (issue a `next`).
    Skip,
}

/// AI data for one artist, exactly as returned by the Zoundhub API.
#[derive(Debug, Clone, Deserialize)]
pub struct ZoundhubArtist {
    /// Spotify artist identifier.
    pub id: String,

    /// Artist display name.
    pub name: String,

    /// AI rating on the site's `1..=5` scale; `None` when unrated.
    pub rating: Option<u8>,

    /// Deezer AI label: `true` when a matched release carries one, `false`
    /// when checked and clear, and `None` (`null`) when unchecked.
    pub deezer: Option<bool>,

    /// Captures any additional unmapped JSON fields (e.g. `sh_score`, `zscore`).
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

/// In-memory skip policy for AI-flagged artists.
///
/// Each track is skipped at most once: its id is remembered in
/// [`Self::skipped`] after a [`Verdict::Skip`], so repeated snapshots of the
/// same track (or a playlist that loops back to it) won't re-trigger the skip.
pub struct AiFilter {
    /// Dataset keyed by artist display name.
    artists: HashMap<String, ZoundhubArtist>,
    /// Minimum rating (`1..=5`) that triggers a skip. `0` disables filtering.
    min_rating: u8,
    /// Whether a Deezer AI label (`deezer_flag == Some(true)`) forces a skip.
    use_deezer: bool,
    /// Track ids already skipped, so each track is skipped at most once.
    skipped: HashSet<String>,
}

impl AiFilter {
    /// Create a filter from the full artist dataset.
    ///
    /// `min_rating` is a value in `1..=5`; a value of `0` disables filtering.
    /// `use_deezer` enables the Deezer-label hard override.
    #[must_use]
    pub fn new(artists: Vec<ZoundhubArtist>, min_rating: u8, use_deezer: bool) -> Self {
        Self {
            artists: artists
                .into_iter()
                .map(|artist| (artist.name.clone(), artist))
                .collect(),
            min_rating,
            use_deezer,
            skipped: HashSet::new(),
        }
    }

    /// Decide whether `track_id` (with `artist_names`) should be skipped.
    ///
    /// The first call for a track records the skip; any later call for the
    /// same track returns [`Verdict::Allow`].
    pub fn evaluate(&mut self, track_id: &str, artist_names: &[String]) -> Verdict {
        if !self.is_enabled() || self.skipped.contains(track_id) {
            return Verdict::Allow;
        }

        for name in artist_names {
            if self
                .artists
                .get(name)
                .is_some_and(|artist| self.flagged(artist))
            {
                self.skipped.insert(track_id.to_owned());
                return Verdict::Skip;
            }
        }

        Verdict::Allow
    }

    /// Whether an artist trips the rating threshold or the Deezer override.
    fn flagged(&self, artist: &ZoundhubArtist) -> bool {
        (self.use_deezer && artist.deezer == Some(true))
            || artist
                .rating
                .is_some_and(|rating| rating >= self.min_rating)
    }

    /// Whether filtering is enabled.
    const fn is_enabled(&self) -> bool {
        self.min_rating > 0
    }
}

/// Load the artist dataset, using (and refreshing) a one-day disk cache.
///
/// Falls back to a stale cache if the download fails but a cache file exists.
///
/// # Errors
///
/// Returns an error if the dataset cannot be downloaded and no cache file is
/// available, or if a cached/loaded file cannot be parsed.
pub async fn load(url: &str, cache_path: &Path) -> Result<Vec<ZoundhubArtist>, Error> {
    if let Some(artists) = read_cache(cache_path, true)? {
        return Ok(artists);
    }

    match download(url).await {
        Ok(bytes) => {
            let artists = parse_artists(&bytes)?;
            if let Some(parent) = cache_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if let Err(err) = fs::write(cache_path, &bytes) {
                warn!("failed to cache AI artist dataset: {err}");
            }
            Ok(artists)
        }
        Err(err) => {
            if let Some(artists) = read_cache(cache_path, false)? {
                warn!("AI artist dataset download failed ({err}); using stale cache");
                Ok(artists)
            } else {
                Err(err)
            }
        }
    }
}

/// Read the cache file, optionally requiring it to be within [`CACHE_TTL`].
fn read_cache(
    cache_path: &Path,
    require_fresh: bool,
) -> Result<Option<Vec<ZoundhubArtist>>, Error> {
    let metadata = match fs::metadata(cache_path) {
        Ok(metadata) => metadata,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    };

    if require_fresh {
        let modified = metadata.modified()?;
        let age = SystemTime::now()
            .duration_since(modified)
            .unwrap_or_default();
        if age > CACHE_TTL {
            return Ok(None);
        }
    }

    let bytes = fs::read(cache_path)?;
    parse_artists(&bytes).map(Some)
}

/// Download the dataset and return its raw bytes.
async fn download(url: &str) -> Result<Vec<u8>, Error> {
    let response = reqwest::get(url).await?.error_for_status()?;
    Ok(response.bytes().await?.to_vec())
}

/// Top-level shape of the Zoundhub dataset response.
#[derive(Deserialize)]
struct ArtistsResponse {
    artists: Vec<ZoundhubArtist>,
}

/// Parse the dataset response into its artist records.
fn parse_artists(bytes: &[u8]) -> Result<Vec<ZoundhubArtist>, Error> {
    Ok(serde_json::from_slice::<ArtistsResponse>(bytes)?.artists)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn artist(name: &str, rating: Option<u8>) -> ZoundhubArtist {
        ZoundhubArtist {
            id: format!("id-{name}"),
            name: name.to_owned(),
            rating,
            deezer: None,
            extra: HashMap::new(),
        }
    }

    fn artist_with_deezer(
        name: &str,
        rating: Option<u8>,
        deezer_flag: Option<bool>,
    ) -> ZoundhubArtist {
        ZoundhubArtist {
            deezer: deezer_flag,
            ..artist(name, rating)
        }
    }

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| (*n).to_owned()).collect()
    }

    #[test]
    fn skips_when_any_artist_is_flagged() {
        let mut filter = AiFilter::new(
            vec![artist("Human", Some(2)), artist("AI", Some(5))],
            4,
            false,
        );

        let verdict = filter.evaluate("spotify:track:1", &names(&["Human", "AI"]));

        assert_eq!(verdict, Verdict::Skip);
    }

    #[test]
    fn allows_when_no_artist_meets_threshold() {
        let mut filter = AiFilter::new(
            vec![artist("Low", Some(2)), artist("Unrated", None)],
            4,
            false,
        );

        let verdict = filter.evaluate("spotify:track:1", &names(&["Low", "Unknown"]));

        assert_eq!(verdict, Verdict::Allow);
    }

    #[test]
    fn skips_each_track_at_most_once() {
        let mut filter = AiFilter::new(vec![artist("AI", Some(5))], 4, false);

        let first = filter.evaluate("spotify:track:1", &names(&["AI"]));
        let second = filter.evaluate("spotify:track:1", &names(&["AI"]));

        assert_eq!(first, Verdict::Skip);
        assert_eq!(second, Verdict::Allow);
    }

    #[test]
    fn disabled_at_zero_threshold() {
        let mut filter = AiFilter::new(vec![artist("AI", Some(5))], 0, false);

        let verdict = filter.evaluate("spotify:track:1", &names(&["AI"]));

        assert_eq!(verdict, Verdict::Allow);
    }

    #[test]
    fn deezer_override_forces_skip_below_rating() {
        let mut filter =
            AiFilter::new(vec![artist_with_deezer("AI", Some(1), Some(true))], 4, true);

        let verdict = filter.evaluate("spotify:track:1", &names(&["AI"]));

        assert_eq!(verdict, Verdict::Skip);
    }

    #[test]
    fn deezer_override_off_ignores_deezer() {
        let mut filter = AiFilter::new(
            vec![artist_with_deezer("AI", Some(1), Some(true))],
            4,
            false,
        );

        let verdict = filter.evaluate("spotify:track:1", &names(&["AI"]));

        assert_eq!(verdict, Verdict::Allow);
    }

    #[test]
    fn deezer_none_or_false_does_not_force() {
        let mut filter = AiFilter::new(
            vec![
                artist_with_deezer("A", Some(1), None),
                artist_with_deezer("B", Some(1), Some(false)),
            ],
            4,
            true,
        );

        let verdict = filter.evaluate("spotify:track:1", &names(&["A", "B"]));

        assert_eq!(verdict, Verdict::Allow);
    }

    #[test]
    fn parses_real_dataset_shape() {
        let bytes = br#"{
            "reference_year": 2026,
            "total": 1,
            "artists": [{
                "id": "1cVK7toWL7pcpX7uHZ1ZDx",
                "slug": "bang-yan",
                "name": "Bang Yan",
                "image": true,
                "added": "2026-12-01T20:53:06.772Z",
                "updated": "2026-12-02T10:44:15.865Z",
                "sh_score": 93.2,
                "releases": 56,
                "debut": "2025",
                "deezer": true,
                "followers": 3653,
                "zscore": 0.69,
                "rating": 5
            }]
        }"#;

        let artists = parse_artists(bytes).unwrap();

        assert_eq!(artists.len(), 1);
        assert_eq!(artists[0].name, "Bang Yan");
        assert_eq!(artists[0].rating, Some(5));
        assert_eq!(artists[0].deezer, Some(true));
        assert_eq!(
            artists[0].extra.get("debut").and_then(Value::as_str),
            Some("2025")
        );
    }
}
