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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum UpdateChannel {
    #[default]
    Stable,
    Rolling,
}

impl UpdateChannel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Stable => "Stable",
            Self::Rolling => "Rolling",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Stable => Self::Rolling,
            Self::Rolling => Self::Stable,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum UpdateMode {
    Off,
    #[default]
    Notify,
    AskBeforeInstall,
}

impl UpdateMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Notify => "Notify",
            Self::AskBeforeInstall => "Ask before install",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::Notify,
            Self::Notify => Self::AskBeforeInstall,
            Self::AskBeforeInstall => Self::Off,
        }
    }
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub followed_teams: Vec<u32>,
    pub followed_competitions: Vec<u32>,
    pub reminders: Vec<u32>,
    pub timezone: DisplayTimezone,
    pub commentary_language: Option<CommentaryLanguage>,
    pub live_only: bool,
    pub followed_only: bool,
    pub default_competition: Option<u32>,
    pub default_team: Option<u32>,
    pub default_date: Option<String>,
    pub default_status_filter: String,
    pub viewing_region: Option<String>,
    pub compact_display: bool,
    pub setup_dismissed: bool,
    #[serde(skip_serializing)]
    pub pending_welcome: bool,
    #[serde(skip_serializing)]
    pub latest_release_notes: Option<String>,
    #[serde(skip_serializing)]
    pub skipped_update_version: Option<String>,
    #[serde(skip_serializing)]
    pub skipped_update_channel: Option<UpdateChannel>,
    pub update_channel: UpdateChannel,
    pub update_mode: UpdateMode,
    pub update_check_on_startup: bool,
    pub update_last_checked: Option<String>,
    pub update_last_error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct GlobalAppPreferences {
    update_channel: UpdateChannel,
    update_mode: UpdateMode,
    update_check_on_startup: bool,
    update_last_checked: Option<String>,
    update_last_error: Option<String>,
    viewing_region: Option<String>,
    app_state_version: u8,
    pending_welcome: bool,
    latest_release_notes: Option<String>,
    skipped_update_version: Option<String>,
    skipped_update_channel: Option<UpdateChannel>,
}

impl From<&Preferences> for GlobalAppPreferences {
    fn from(preferences: &Preferences) -> Self {
        Self {
            update_channel: preferences.update_channel,
            update_mode: preferences.update_mode,
            update_check_on_startup: preferences.update_check_on_startup,
            update_last_checked: preferences.update_last_checked.clone(),
            update_last_error: preferences.update_last_error.clone(),
            viewing_region: preferences.viewing_region.clone(),
            app_state_version: 1,
            pending_welcome: preferences.pending_welcome,
            latest_release_notes: preferences.latest_release_notes.clone(),
            skipped_update_version: preferences.skipped_update_version.clone(),
            skipped_update_channel: preferences.skipped_update_channel,
        }
    }
}

impl GlobalAppPreferences {
    fn apply(self, preferences: &mut Preferences) {
        preferences.update_channel = self.update_channel;
        preferences.update_mode = self.update_mode;
        preferences.update_check_on_startup = self.update_check_on_startup;
        preferences.update_last_checked = self.update_last_checked;
        preferences.update_last_error = self.update_last_error;
        preferences.viewing_region = self.viewing_region;
        if self.app_state_version >= 1 {
            preferences.pending_welcome = self.pending_welcome;
            preferences.latest_release_notes = self.latest_release_notes;
            preferences.skipped_update_version = self.skipped_update_version;
            preferences.skipped_update_channel = self.skipped_update_channel;
        }
    }
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            followed_teams: Vec::new(),
            followed_competitions: Vec::new(),
            reminders: Vec::new(),
            timezone: DisplayTimezone::default(),
            commentary_language: None,
            live_only: false,
            followed_only: false,
            default_competition: None,
            default_team: None,
            default_date: None,
            default_status_filter: "all".to_owned(),
            viewing_region: None,
            compact_display: false,
            setup_dismissed: false,
            pending_welcome: false,
            latest_release_notes: None,
            skipped_update_version: None,
            skipped_update_channel: None,
            update_channel: UpdateChannel::default(),
            update_mode: UpdateMode::default(),
            update_check_on_startup: true,
            update_last_checked: None,
            update_last_error: None,
        }
    }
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
            );
            CREATE TABLE IF NOT EXISTS global_update_preferences (
               id INTEGER PRIMARY KEY CHECK (id = 1),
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
    let mut preferences = payload
        .map(|payload| serde_json::from_str(&payload).context("decoding user preferences"))
        .transpose()
        .map(|preferences| preferences.unwrap_or_default())?;
    let updates: Option<String> = connection
        .query_row(
            "SELECT payload FROM global_update_preferences WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .optional()
        .context("reading global update preferences")?;
    if let Some(updates) = updates {
        let updates: GlobalAppPreferences =
            serde_json::from_str(&updates).context("decoding global update preferences")?;
        updates.apply(&mut preferences);
    }
    Ok(preferences)
}

fn save_preferences(path: &Path, source_id: &str, preferences: Preferences) -> Result<()> {
    let connection = open_database(path)?;
    let payload =
        serde_json::to_string(&preferences).context("encoding user preferences for SQLite")?;
    let update_preferences = serde_json::to_string(&GlobalAppPreferences::from(&preferences))
        .context("encoding global update preferences for SQLite")?;
    connection
        .execute(
            "INSERT INTO user_preferences_by_source (source_id, payload) VALUES (?1, ?2)
             ON CONFLICT(source_id) DO UPDATE SET payload = excluded.payload",
            params![source_id, payload],
        )
        .context("saving user preferences to SQLite")?;
    connection
        .execute(
            "INSERT INTO global_update_preferences (id, payload) VALUES (1, ?1)
             ON CONFLICT(id) DO UPDATE SET payload = excluded.payload",
            [update_preferences],
        )
        .context("saving global update preferences to SQLite")?;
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
            default_competition: Some(2021),
            default_team: Some(64),
            default_date: Some("2026-12-13".to_owned()),
            default_status_filter: "live".to_owned(),
            viewing_region: Some("GB".to_owned()),
            compact_display: true,
            setup_dismissed: true,
            ..Preferences::default()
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

    #[tokio::test]
    async fn update_settings_are_shared_between_data_providers() {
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
        primary
            .save(Preferences {
                update_channel: UpdateChannel::Rolling,
                update_mode: UpdateMode::AskBeforeInstall,
                viewing_region: Some("GB".to_owned()),
                ..Preferences::default()
            })
            .await
            .expect("save global update settings");

        let community_preferences = community.load().await.expect("load community settings");
        assert_eq!(community_preferences.update_channel, UpdateChannel::Rolling);
        assert_eq!(
            community_preferences.update_mode,
            UpdateMode::AskBeforeInstall
        );
        assert_eq!(community_preferences.viewing_region.as_deref(), Some("GB"));
        assert!(community_preferences.followed_teams.is_empty());
    }

    #[tokio::test]
    async fn welcome_and_skipped_version_are_global_not_provider_scoped() {
        let directory = tempfile::tempdir().expect("temporary preferences directory");
        let path = directory.path().join("sportui.sqlite3");
        let primary = PreferencesStore {
            path: path.clone(),
            source_id: "football-data.org".to_owned(),
        };
        let community = PreferencesStore {
            path: path.clone(),
            source_id: "openligadb:bl1:2026".to_owned(),
        };
        primary
            .save(Preferences {
                pending_welcome: true,
                latest_release_notes: Some("Release notes".to_owned()),
                skipped_update_version: Some("1.2.3".to_owned()),
                skipped_update_channel: Some(UpdateChannel::Stable),
                ..Preferences::default()
            })
            .await
            .expect("save global application state");

        let provider_payload: String = Connection::open(&path)
            .expect("open preferences database")
            .query_row(
                "SELECT payload FROM user_preferences_by_source WHERE source_id = ?1",
                ["football-data.org"],
                |row| row.get(0),
            )
            .expect("read provider preferences");
        assert!(!provider_payload.contains("pending_welcome"));
        assert!(!provider_payload.contains("latest_release_notes"));
        assert!(!provider_payload.contains("skipped_update_version"));

        let restored = community.load().await.expect("load from another provider");
        assert!(restored.pending_welcome);
        assert_eq!(
            restored.latest_release_notes.as_deref(),
            Some("Release notes")
        );
        assert_eq!(restored.skipped_update_version.as_deref(), Some("1.2.3"));
        assert_eq!(restored.skipped_update_channel, Some(UpdateChannel::Stable));
        community
            .save(Preferences {
                followed_teams: vec![12],
                ..restored
            })
            .await
            .expect("save provider settings without losing global state");
        assert!(
            primary
                .load()
                .await
                .expect("reload global state")
                .pending_welcome
        );
    }
}
