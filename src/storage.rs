use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chrono::{DateTime, NaiveDate, Utc};
use directories::ProjectDirs;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::domain::Fixture;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DisplayTimezone {
    #[default]
    Local,
    Utc,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CommentaryLanguage {
    Arabic,
    English,
    Spanish,
}

impl CommentaryLanguage {
    pub fn label(self) -> &'static str {
        match self {
            Self::Arabic => "Arabic",
            Self::English => "English",
            Self::Spanish => "Spanish",
        }
    }

    pub fn next(self) -> Option<Self> {
        match self {
            Self::Arabic => Some(Self::English),
            Self::English => Some(Self::Spanish),
            Self::Spanish => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub followed_teams: Vec<u32>,
    pub followed_competitions: Vec<u32>,
    pub reminders: Vec<u32>,
    pub timezone: DisplayTimezone,
    pub commentary_language: Option<CommentaryLanguage>,
    pub live_only: bool,
    pub followed_only: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CachedSnapshot {
    pub fetched_at: DateTime<Utc>,
    pub fixtures: Vec<Fixture>,
}

#[derive(Clone)]
pub struct FixtureCache {
    path: PathBuf,
}

impl FixtureCache {
    pub fn new() -> Result<Self> {
        let directories = ProjectDirs::from("org", "sportui", "SportUI")
            .context("finding the per-user SportUI data directory")?;
        Ok(Self {
            path: directories.data_local_dir().join("fixtures.sqlite3"),
        })
    }

    pub async fn load(&self, source_id: &str, date: NaiveDate) -> Result<Option<CachedSnapshot>> {
        let path = self.path.clone();
        let source_id = source_id.to_owned();
        tokio::task::spawn_blocking(move || load_snapshot(&path, &source_id, date))
            .await
            .context("waiting for fixture cache read")?
    }

    pub async fn save(
        &self,
        source_id: &str,
        date: NaiveDate,
        snapshot: CachedSnapshot,
    ) -> Result<()> {
        let path = self.path.clone();
        let source_id = source_id.to_owned();
        tokio::task::spawn_blocking(move || save_snapshot(&path, &source_id, date, snapshot))
            .await
            .context("waiting for fixture cache write")?
    }
}

#[derive(Clone)]
pub struct PreferencesStore {
    path: PathBuf,
    source_id: String,
}

impl PreferencesStore {
    pub fn new(source_id: &str) -> Result<Self> {
        let directories = ProjectDirs::from("org", "sportui", "SportUI")
            .context("finding the per-user SportUI data directory")?;
        Ok(Self {
            path: directories.data_local_dir().join("fixtures.sqlite3"),
            source_id: source_id.to_owned(),
        })
    }

    pub async fn load(&self) -> Result<Preferences> {
        let path = self.path.clone();
        let source_id = self.source_id.clone();
        tokio::task::spawn_blocking(move || load_preferences(&path, &source_id))
            .await
            .context("waiting for preferences read")?
    }

    pub async fn save(&self, preferences: Preferences) -> Result<()> {
        let path = self.path.clone();
        let source_id = self.source_id.clone();
        tokio::task::spawn_blocking(move || save_preferences(&path, &source_id, preferences))
            .await
            .context("waiting for preferences write")?
    }
}

fn open_database(path: &Path) -> Result<Connection> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).context("creating SportUI data directory")?;
    }
    let connection = Connection::open(path).context("opening SQLite fixture cache")?;
    connection
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS fixture_snapshots (
                match_date TEXT PRIMARY KEY NOT NULL,
                fetched_at TEXT NOT NULL,
                payload TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS fixture_snapshots_by_source (
                source_id TEXT NOT NULL,
                match_date TEXT NOT NULL,
                fetched_at TEXT NOT NULL,
                payload TEXT NOT NULL,
                PRIMARY KEY (source_id, match_date)
            );
            INSERT OR IGNORE INTO fixture_snapshots_by_source
                (source_id, match_date, fetched_at, payload)
            SELECT 'football-data.org', match_date, fetched_at, payload
            FROM fixture_snapshots;
            CREATE TABLE IF NOT EXISTS user_preferences (
               id INTEGER PRIMARY KEY CHECK (id = 1),
               payload TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS user_preferences_by_source (
               source_id TEXT PRIMARY KEY NOT NULL,
               payload TEXT NOT NULL
            );",
        )
        .context("initializing SQLite fixture cache")?;
    connection
        .execute(
            "INSERT OR IGNORE INTO user_preferences_by_source (source_id, payload)
             SELECT 'football-data.org', payload FROM user_preferences WHERE id = 1",
            [],
        )
        .context("migrating user preferences to provider-specific storage")?;
    Ok(connection)
}

fn load_preferences(path: &Path, source_id: &str) -> Result<Preferences> {
    let connection = open_database(path)?;
    let payload: Option<String> = connection
        .query_row(
            "SELECT payload FROM user_preferences_by_source WHERE source_id = ?1",
            [source_id],
            |row| row.get(0),
        )
        .optional()
        .context("reading user preferences from SQLite")?;
    payload
        .map(|payload| serde_json::from_str(&payload).context("decoding user preferences"))
        .transpose()
        .map(|preferences| preferences.unwrap_or_default())
}

fn save_preferences(path: &Path, source_id: &str, preferences: Preferences) -> Result<()> {
    let connection = open_database(path)?;
    let payload =
        serde_json::to_string(&preferences).context("encoding user preferences for SQLite")?;
    connection
        .execute(
            "INSERT INTO user_preferences_by_source (source_id, payload) VALUES (?1, ?2)
             ON CONFLICT(source_id) DO UPDATE SET payload = excluded.payload",
            params![source_id, payload],
        )
        .context("saving user preferences to SQLite")?;
    Ok(())
}

fn load_snapshot(path: &Path, source_id: &str, date: NaiveDate) -> Result<Option<CachedSnapshot>> {
    let connection = open_database(path)?;
    let row: Option<(String, String)> = connection
        .query_row(
            "SELECT fetched_at, payload FROM fixture_snapshots_by_source
             WHERE source_id = ?1 AND match_date = ?2",
            params![source_id, date.format("%Y-%m-%d").to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .context("reading fixture snapshot from SQLite")?;
    row.map(|(fetched_at, payload)| {
        let fetched_at = DateTime::parse_from_rfc3339(&fetched_at)
            .context("parsing cached fixture timestamp")?
            .with_timezone(&Utc);
        let fixtures = serde_json::from_str(&payload).context("decoding cached fixtures")?;
        Ok(CachedSnapshot {
            fetched_at,
            fixtures,
        })
    })
    .transpose()
}

fn save_snapshot(
    path: &Path,
    source_id: &str,
    date: NaiveDate,
    snapshot: CachedSnapshot,
) -> Result<()> {
    let connection = open_database(path)?;
    let payload =
        serde_json::to_string(&snapshot.fixtures).context("encoding fixtures for SQLite")?;
    connection
        .execute(
            "INSERT INTO fixture_snapshots_by_source (source_id, match_date, fetched_at, payload)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(source_id, match_date) DO UPDATE SET
               fetched_at = excluded.fetched_at,
               payload = excluded.payload",
            params![
                source_id,
                date.format("%Y-%m-%d").to_string(),
                snapshot.fetched_at.to_rfc3339(),
                payload,
            ],
        )
        .context("saving fixture snapshot to SQLite")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cache_round_trips_normalized_fixtures_by_date() {
        let directory = tempfile::tempdir().expect("temporary cache directory");
        let cache = FixtureCache {
            path: directory.path().join("fixtures.sqlite3"),
        };
        let date = NaiveDate::from_ymd_opt(2026, 12, 12).expect("valid date");
        let fixtures = crate::mock::fixtures();
        let fetched_at = Utc::now();

        cache
            .save(
                "football-data.org",
                date,
                CachedSnapshot {
                    fetched_at,
                    fixtures: fixtures.clone(),
                },
            )
            .await
            .expect("cache write");
        let snapshot = cache
            .load("football-data.org", date)
            .await
            .expect("cache read")
            .expect("snapshot");

        assert_eq!(snapshot.fixtures.len(), fixtures.len());
        assert_eq!(snapshot.fixtures[0].home.name, fixtures[0].home.name);
        assert_eq!(snapshot.fetched_at, fetched_at);
        assert!(
            cache
                .load(
                    "football-data.org",
                    NaiveDate::from_ymd_opt(2026, 12, 13).unwrap()
                )
                .await
                .expect("other date cache read")
                .is_none()
        );
        assert!(
            cache
                .load("openligadb:bl1:2026", date)
                .await
                .expect("other provider cache read")
                .is_none()
        );
    }

    #[tokio::test]
    async fn migrates_legacy_cache_rows_to_the_football_data_source() {
        let directory = tempfile::tempdir().expect("temporary cache directory");
        let path = directory.path().join("fixtures.sqlite3");
        let date = NaiveDate::from_ymd_opt(2026, 12, 12).expect("valid date");
        let fixtures = crate::mock::fixtures();
        let fetched_at = Utc::now();
        let connection = Connection::open(&path).expect("create legacy cache");
        connection
            .execute_batch(
                "CREATE TABLE fixture_snapshots (
                    match_date TEXT PRIMARY KEY NOT NULL,
                    fetched_at TEXT NOT NULL,
                    payload TEXT NOT NULL
                );
                CREATE TABLE user_preferences (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    payload TEXT NOT NULL
                );",
            )
            .expect("create legacy cache schema");
        let legacy_preferences = Preferences {
            followed_teams: vec![40],
            ..Preferences::default()
        };
        connection
            .execute(
                "INSERT INTO fixture_snapshots (match_date, fetched_at, payload)
                 VALUES (?1, ?2, ?3)",
                params![
                    date.format("%Y-%m-%d").to_string(),
                    fetched_at.to_rfc3339(),
                    serde_json::to_string(&fixtures).expect("serialize fixtures"),
                ],
            )
            .expect("insert legacy snapshot");
        connection
            .execute(
                "INSERT INTO user_preferences (id, payload) VALUES (1, ?1)",
                [serde_json::to_string(&legacy_preferences).expect("serialize preferences")],
            )
            .expect("insert legacy preferences");
        drop(connection);

        let cache = FixtureCache { path };
        let migrated = cache
            .load("football-data.org", date)
            .await
            .expect("read migrated cache")
            .expect("migrated snapshot");
        assert_eq!(migrated.fixtures.len(), fixtures.len());
        assert_eq!(migrated.fetched_at, fetched_at);
        let preferences = PreferencesStore {
            path: directory.path().join("fixtures.sqlite3"),
            source_id: "football-data.org".to_owned(),
        };
        assert_eq!(
            preferences.load().await.expect("migrate old preferences"),
            legacy_preferences
        );
        assert!(
            cache
                .load("openligadb:bl1:2026", date)
                .await
                .expect("read alternative provider cache")
                .is_none()
        );
    }

    #[tokio::test]
    async fn preferences_round_trip_and_default_when_unset() {
        let directory = tempfile::tempdir().expect("temporary preferences directory");
        let store = PreferencesStore {
            path: directory.path().join("sportui.sqlite3"),
            source_id: "football-data.org".to_owned(),
        };
        assert_eq!(
            store.load().await.expect("default preferences"),
            Preferences::default()
        );

        let preferences = Preferences {
            followed_teams: vec![64, 65],
            followed_competitions: vec![2021],
            reminders: vec![42],
            timezone: DisplayTimezone::Utc,
            commentary_language: Some(CommentaryLanguage::Arabic),
            live_only: true,
            followed_only: false,
        };
        store
            .save(preferences.clone())
            .await
            .expect("save preferences");
        assert_eq!(store.load().await.expect("load preferences"), preferences);
    }

    #[test]
    fn old_preferences_without_commentary_language_still_decode() {
        let preferences: Preferences = serde_json::from_str(
            r#"{"followed_teams":[],"followed_competitions":[],"reminders":[],"timezone":"Local","live_only":false,"followed_only":false}"#,
        )
        .expect("decode preferences created before commentary preference existed");

        assert_eq!(preferences.commentary_language, None);
    }

    #[tokio::test]
    async fn preferences_are_isolated_between_data_providers() {
        let directory = tempfile::tempdir().expect("temporary preferences directory");
        let path = directory.path().join("sportui.sqlite3");
        let primary = PreferencesStore {
            path: path.clone(),
            source_id: "football-data.org".to_owned(),
        };
        let community = PreferencesStore {
            path,
            source_id: "openligadb:bl1:2026".to_owned(),
        };
        let primary_preferences = Preferences {
            followed_teams: vec![40],
            ..Preferences::default()
        };
        primary
            .save(primary_preferences.clone())
            .await
            .expect("save primary preferences");

        assert_eq!(
            community.load().await.expect("community defaults"),
            Preferences::default()
        );
        community
            .save(Preferences {
                followed_teams: vec![12],
                ..Preferences::default()
            })
            .await
            .expect("save community preferences");
        assert_eq!(
            primary.load().await.expect("primary preferences"),
            primary_preferences
        );
    }
}
