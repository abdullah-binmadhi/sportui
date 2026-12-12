use chrono::{DateTime, Local, Utc};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Competition {
    pub id: u32,
    pub code: Option<String>,
    pub name: String,
    pub country: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Team {
    pub id: u32,
    pub name: String,
    pub code: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Score {
    pub home: Option<u16>,
    pub away: Option<u16>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "state", content = "value", rename_all = "snake_case")]
pub enum MatchStatus {
    Live { minute: Option<u16> },
    HalfTime,
    Scheduled,
    FullTime,
    Delayed(String),
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchEventKind {
    Goal,
    YellowCard,
    RedCard,
    Substitution,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MatchEvent {
    pub minute: String,
    pub kind: MatchEventKind,
    pub team_code: String,
    pub description: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LineupPlayer {
    pub name: String,
    pub position: Option<String>,
    pub shirt_number: Option<u8>,
    pub is_substitute: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MatchStatistic {
    pub name: String,
    pub home: String,
    pub away: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Fixture {
    pub id: u32,
    pub competition: Competition,
    pub home: Team,
    pub away: Team,
    pub score: Score,
    pub status: MatchStatus,
    pub utc_date: String,
    pub events: Vec<MatchEvent>,
    pub home_lineup: Vec<LineupPlayer>,
    pub away_lineup: Vec<LineupPlayer>,
    pub statistics: Vec<MatchStatistic>,
}

impl Fixture {
    pub fn status_label(&self) -> String {
        match &self.status {
            MatchStatus::Live {
                minute: Some(minute),
            } => format!("{minute}'"),
            MatchStatus::Live { minute: None } => "LIVE".to_owned(),
            MatchStatus::HalfTime => "HT".to_owned(),
            MatchStatus::Scheduled => DateTime::parse_from_rfc3339(&self.utc_date)
                .map(|date| date.with_timezone(&Local).format("%H:%M").to_string())
                .unwrap_or_else(|_| "SCHEDULED".to_owned()),
            MatchStatus::FullTime => "FT".to_owned(),
            MatchStatus::Delayed(status) => status.to_uppercase(),
        }
    }

    pub fn is_live(&self) -> bool {
        matches!(
            self.status,
            MatchStatus::Live { .. } | MatchStatus::HalfTime
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataFreshness {
    Demo,
    Fresh,
    Cached,
    Loading,
    Offline,
    ApiError,
    Empty,
}

impl DataFreshness {
    pub fn label(self) -> &'static str {
        match self {
            Self::Demo => "DEMO DATA · provider token not configured",
            Self::Fresh => "PROVIDER DATA · latest request succeeded",
            Self::Cached => "STALE CACHE · showing last successful update",
            Self::Loading => "LOADING · requesting football fixtures",
            Self::Offline => "OFFLINE · showing saved fixtures",
            Self::ApiError => "API ERROR · showing last known fixtures",
            Self::Empty => "NO FIXTURES · no matches for this date",
        }
    }

    pub fn fixtures_visible(self) -> bool {
        !matches!(self, Self::Empty)
    }

    pub fn is_warning(self) -> bool {
        matches!(self, Self::Cached | Self::Offline | Self::ApiError)
    }
}

pub fn today_utc() -> chrono::NaiveDate {
    Utc::now().date_naive()
}
