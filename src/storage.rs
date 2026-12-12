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

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub followed_teams: Vec<u32>,
    pub followed_competitions: Vec<u32>,
    pub reminders: Vec<u32>,
    pub timezone: DisplayTimezone,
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

    pub async fn load(&self, date: NaiveDate) -> Result<Option<CachedSnapshot>> {
        let path = self.path.clone();
        tokio::task::spawn_blocking(move || load_snapshot(&path, date))
            .await
            .context("waiting for fixture cache read")?
    }

    pub async fn save(&self, date: NaiveDate, snapshot: CachedSnapshot) -> Result<()> {
        let path = self.path.clone();
        tokio::task::spawn_blocking(move || save_snapshot(&path, date, snapshot))
            .await
            .context("waiting for fixture cache write")?
    }
}

#[derive(Clone)]
pub struct PreferencesStore {
    path: PathBuf,
}

impl PreferencesStore {
    pub fn new() -> Result<Self> {
        let directories = ProjectDirs::from("org", "sportui", "SportUI")
            .context("finding the per-user SportUI data directory")?;
        Ok(Self {
            path: directories.data_local_dir().join("fixtures.sqlite3"),
        })
    }

    pub async fn load(&self) -> Result<Preferences> {
        let path = self.path.clone();
        tokio::task::spawn_blocking(move || load_preferences(&path))
            .await
            .context("waiting for preferences read")?
    }

    pub async fn save(&self, preferences: Preferences) -> Result<()> {
        let path = self.path.clone();
        tokio::task::spawn_blocking(move || save_preferences(&path, preferences))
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
            CREATE TABLE IF NOT EXISTS user_preferences (
               id INTEGER PRIMARY KEY CHECK (id = 1),
               payload TEXT NOT NULL
            );",
        )
        .context("initializing SQLite fixture cache")?;
    Ok(connection)
}

fn load_preferences(path: &Path) -> Result<Preferences> {
    let connection = open_database(path)?;
    let payload: Option<String> = connection
        .query_row(
            "SELECT payload FROM user_preferences WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .optional()
        .context("reading user preferences from SQLite")?;
    payload
        .map(|payload| serde_json::from_str(&payload).context("decoding user preferences"))
        .transpose()
        .map(|preferences| preferences.unwrap_or_default())
}

fn save_preferences(path: &Path, preferences: Preferences) -> Result<()> {
    let connection = open_database(path)?;
    let payload =
        serde_json::to_string(&preferences).context("encoding user preferences for SQLite")?;
    connection
        .execute(
            "INSERT INTO user_preferences (id, payload) VALUES (1, ?1)
             ON CONFLICT(id) DO UPDATE SET payload = excluded.payload",
            [payload],
        )
        .context("saving user preferences to SQLite")?;
    Ok(())
}

fn load_snapshot(path: &Path, date: NaiveDate) -> Result<Option<CachedSnapshot>> {
    let connection = open_database(path)?;
    let row: Option<(String, String)> = connection
        .query_row(
            "SELECT fetched_at, payload FROM fixture_snapshots WHERE match_date = ?1",
            [date.format("%Y-%m-%d").to_string()],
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

fn save_snapshot(path: &Path, date: NaiveDate, snapshot: CachedSnapshot) -> Result<()> {
    let connection = open_database(path)?;
    let payload =
        serde_json::to_string(&snapshot.fixtures).context("encoding fixtures for SQLite")?;
    connection
        .execute(
            "INSERT INTO fixture_snapshots (match_date, fetched_at, payload)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(match_date) DO UPDATE SET
               fetched_at = excluded.fetched_at,
               payload = excluded.payload",
            params![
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
                date,
                CachedSnapshot {
                    fetched_at,
                    fixtures: fixtures.clone(),
                },
            )
            .await
            .expect("cache write");
        let snapshot = cache
            .load(date)
            .await
            .expect("cache read")
            .expect("snapshot");

        assert_eq!(snapshot.fixtures.len(), fixtures.len());
        assert_eq!(snapshot.fixtures[0].home.name, fixtures[0].home.name);
        assert_eq!(snapshot.fetched_at, fetched_at);
        assert!(
            cache
                .load(NaiveDate::from_ymd_opt(2026, 12, 13).unwrap())
                .await
                .expect("other date cache read")
                .is_none()
        );
    }

    #[tokio::test]
    async fn preferences_round_trip_and_default_when_unset() {
        let directory = tempfile::tempdir().expect("temporary preferences directory");
        let store = PreferencesStore {
            path: directory.path().join("sportui.sqlite3"),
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
            live_only: true,
            followed_only: false,
        };
        store
            .save(preferences.clone())
            .await
            .expect("save preferences");
        assert_eq!(store.load().await.expect("load preferences"), preferences);
    }
}
