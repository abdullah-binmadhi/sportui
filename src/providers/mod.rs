use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use chrono::{NaiveDate, Utc};

use crate::domain::Fixture;

pub mod api_football;
pub mod football_data;
pub mod openliga_db;
pub mod stream;
pub mod viewing;

pub const FOOTBALL_DATA_CACHE_KEY: &str = "football-data.org";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProviderChoice {
    FootballData,
    OpenLigaDb,
    Demo,
}

pub enum DataProvider {
    FootballData(football_data::FootballDataClient),
    OpenLigaDb(Box<openliga_db::OpenLigaDbClient>),
}

impl DataProvider {
    pub fn from_env() -> Result<Option<Self>> {
        let selection = match std::env::var("SPORTUI_DATA_PROVIDER") {
            Ok(value) => Some(value),
            Err(std::env::VarError::NotPresent) => None,
            Err(error) => return Err(error).context("reading SPORTUI_DATA_PROVIDER"),
        };
        let token_configured = std::env::var_os("FOOTBALL_DATA_TOKEN").is_some();
        match provider_choice(selection.as_deref(), token_configured)? {
            ProviderChoice::FootballData => Ok(Some(Self::FootballData(
                football_data::FootballDataClient::from_env()?.ok_or_else(|| {
                    anyhow!("SPORTUI_DATA_PROVIDER=football-data requires FOOTBALL_DATA_TOKEN")
                })?,
            ))),
            ProviderChoice::OpenLigaDb => Ok(Some(Self::OpenLigaDb(Box::new(
                openliga_db::OpenLigaDbClient::from_env()?,
            )))),
            ProviderChoice::Demo => Ok(None),
        }
    }

    pub fn cache_key(&self) -> String {
        match self {
            Self::FootballData(_) => FOOTBALL_DATA_CACHE_KEY.to_owned(),
            Self::OpenLigaDb(client) => client.cache_key(),
        }
    }

    pub fn source_label(&self) -> String {
        match self {
            Self::FootballData(_) => "football-data.org v4".to_owned(),
            Self::OpenLigaDb(client) => client.source_label(),
        }
    }

    pub async fn competitions(&self) -> Result<Vec<crate::domain::Competition>> {
        match self {
            Self::FootballData(client) => client.competitions().await,
            Self::OpenLigaDb(client) => client.competitions().await,
        }
    }

    pub fn cache_key_for(&self, competition_id: Option<u32>) -> String {
        match self {
            Self::FootballData(_) => FOOTBALL_DATA_CACHE_KEY.to_owned(),
            Self::OpenLigaDb(client) => client.cache_key_for(competition_id),
        }
    }

    pub fn competition_selection_requires_fetch(&self) -> bool {
        matches!(self, Self::OpenLigaDb(_))
    }

    pub fn poll_interval(&self, date: NaiveDate, fixtures: &[Fixture]) -> Duration {
        match self {
            Self::FootballData(_) => {
                if Utc::now().date_naive() == date || fixtures.iter().any(Fixture::is_live) {
                    Duration::from_secs(60)
                } else {
                    Duration::from_secs(300)
                }
            }
            Self::OpenLigaDb(_) => Duration::from_secs(300),
        }
    }

    pub async fn matches_on(
        &self,
        date: NaiveDate,
        competition_id: Option<u32>,
    ) -> Result<Vec<Fixture>> {
        match self {
            Self::FootballData(client) => client.matches_on(date).await,
            Self::OpenLigaDb(client) => client.matches_on(date, competition_id).await,
        }
    }

    pub fn rate_limit_retry_after(&self, error: &anyhow::Error) -> Option<Duration> {
        match self {
            Self::FootballData(_) => error
                .downcast_ref::<football_data::RateLimitError>()
                .map(|error| error.retry_after),
            Self::OpenLigaDb(_) => error
                .downcast_ref::<openliga_db::RateLimitError>()
                .map(|error| error.retry_after),
        }
    }

    pub async fn diagnose(&self) -> String {
        match self {
            Self::FootballData(client) => client.diagnose().await.message(),
            Self::OpenLigaDb(client) => client.diagnose().await,
        }
    }
}

fn provider_choice(selection: Option<&str>, token_configured: bool) -> Result<ProviderChoice> {
    match selection {
        Some("football-data") => Ok(ProviderChoice::FootballData),
        Some("openligadb") => Ok(ProviderChoice::OpenLigaDb),
        Some("demo") => Ok(ProviderChoice::Demo),
        Some(value) => Err(anyhow!(
            "unsupported SPORTUI_DATA_PROVIDER value {value:?}; use football-data, openligadb, or demo"
        )),
        None if token_configured => Ok(ProviderChoice::FootballData),
        None => Ok(ProviderChoice::OpenLigaDb),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_selection_defaults_to_openligadb_without_a_token() {
        assert_eq!(
            provider_choice(None, false).expect("default provider"),
            ProviderChoice::OpenLigaDb
        );
        assert_eq!(
            provider_choice(None, true).expect("token selects football-data"),
            ProviderChoice::FootballData
        );
        assert_eq!(
            provider_choice(Some("demo"), true).expect("explicit demo selection"),
            ProviderChoice::Demo
        );
    }

    #[test]
    fn rejects_unknown_provider_selection() {
        assert!(provider_choice(Some("unknown"), false).is_err());
    }
}
