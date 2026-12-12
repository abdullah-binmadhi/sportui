use std::{collections::HashMap, error::Error, fmt, time::Duration};

use anyhow::{Context, Result, anyhow};
use chrono::NaiveDate;
use reqwest::{Client, StatusCode};
use serde::Deserialize;
use serde_json::Value;

use crate::domain::{
    Competition, Fixture, LineupPlayer, MatchEvent, MatchEventKind, MatchStatistic, MatchStatus,
    Score, Team,
};

const API_BASE: &str = "https://api.football-data.org/v4";

#[derive(Debug)]
pub struct RateLimitError {
    pub retry_after: Duration,
}

impl fmt::Display for RateLimitError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "football-data.org rate limit reached; retry after {}s",
            self.retry_after.as_secs()
        )
    }
}

impl Error for RateLimitError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderCheck {
    Available,
    AccessDenied,
    RateLimited,
    HttpError(StatusCode),
    NetworkError,
}

impl ProviderCheck {
    fn from_status(status: StatusCode) -> Self {
        if status.is_success() {
            Self::Available
        } else if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
            Self::AccessDenied
        } else if status == StatusCode::TOO_MANY_REQUESTS {
            Self::RateLimited
        } else {
            Self::HttpError(status)
        }
    }

    pub fn message(self) -> String {
        match self {
            Self::Available => "Provider API reachable; credentials accepted.".to_owned(),
            Self::AccessDenied => {
                "Provider API reachable, but token or subscription access was rejected.".to_owned()
            }
            Self::RateLimited => {
                "Provider API reachable, but the account is currently rate limited.".to_owned()
            }
            Self::HttpError(status) => {
                format!("Provider API reachable, but returned HTTP {status}.")
            }
            Self::NetworkError => {
                "Network request failed; check connectivity, DNS, proxy, and TLS settings."
                    .to_owned()
            }
        }
    }
}

pub struct FootballDataClient {
    client: Client,
}

impl FootballDataClient {
    pub fn from_env() -> Result<Option<Self>> {
        let Some(token) = std::env::var_os("FOOTBALL_DATA_TOKEN") else {
            return Ok(None);
        };
        let token = token
            .into_string()
            .map_err(|_| anyhow!("FOOTBALL_DATA_TOKEN is not valid UTF-8"))?;
        let token = token.trim().to_owned();
        if token.is_empty() {
            return Err(anyhow!("FOOTBALL_DATA_TOKEN is set but empty"));
        }

        let client = Client::builder()
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("sportui/", env!("CARGO_PKG_VERSION")))
            .default_headers({
                let mut headers = reqwest::header::HeaderMap::new();
                headers.insert("X-Auth-Token", token_header_value(&token)?);
                headers
            })
            .build()
            .context("building football-data.org HTTP client")?;
        Ok(Some(Self { client }))
    }

    pub async fn matches_on(&self, date: NaiveDate) -> Result<Vec<Fixture>> {
        let response = self
            .client
            .get(format!("{API_BASE}/matches"))
            .query(&[("date", date.format("%Y-%m-%d").to_string())])
            .send()
            .await
            .context("requesting football-data.org fixtures")?;

        if response.status() == StatusCode::TOO_MANY_REQUESTS {
            let retry_after = response
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(60);
            return Err(RateLimitError {
                retry_after: Duration::from_secs(retry_after),
            }
            .into());
        }
        if !response.status().is_success() {
            let status = response.status();
            let explanation = match status {
                StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                    "check the token and its subscription access"
                }
                _ => "try again later",
            };
            return Err(anyhow!(
                "football-data.org returned HTTP {status}; {explanation}"
            ));
        }

        let response: MatchList = response
            .json()
            .await
            .context("decoding football-data.org fixtures")?;
        let mut fixtures: Vec<Fixture> = response.matches.into_iter().map(Fixture::from).collect();
        fixtures.sort_by(|left, right| left.utc_date.cmp(&right.utc_date));
        Ok(fixtures)
    }

    pub async fn competitions(&self) -> Result<Vec<Competition>> {
        let response = self
            .client
            .get(format!("{API_BASE}/competitions"))
            .send()
            .await
            .context("requesting football-data.org competitions")?;
        if response.status() == StatusCode::TOO_MANY_REQUESTS {
            let retry_after = response
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(60);
            return Err(RateLimitError {
                retry_after: Duration::from_secs(retry_after),
            }
            .into());
        }
        if !response.status().is_success() {
            let status = response.status();
            return Err(anyhow!(
                "football-data.org competitions returned HTTP {status}; check token access and subscription coverage"
            ));
        }

        let response: CompetitionList = response
            .json()
            .await
            .context("decoding football-data.org competitions")?;
        let mut competitions: Vec<Competition> = response
            .competitions
            .into_iter()
            .map(|competition| Competition {
                id: competition.id,
                code: competition.code,
                name: competition.name,
                country: competition
                    .area
                    .map(|area| area.name)
                    .unwrap_or_else(|| "Unknown".to_owned()),
            })
            .collect();
        competitions.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(competitions)
    }

    pub async fn diagnose(&self) -> ProviderCheck {
        let response = self
            .client
            .get(format!("{API_BASE}/matches"))
            .query(&[("date", chrono::Utc::now().date_naive().to_string())])
            .send()
            .await;

        match response {
            Ok(response) => ProviderCheck::from_status(response.status()),
            Err(_) => ProviderCheck::NetworkError,
        }
    }
}

fn token_header_value(token: &str) -> Result<reqwest::header::HeaderValue> {
    reqwest::header::HeaderValue::from_str(token)
        .context("FOOTBALL_DATA_TOKEN contains invalid header characters")
}

#[derive(Deserialize)]
struct MatchList {
    #[serde(default)]
    matches: Vec<ApiMatch>,
}

#[derive(Deserialize)]
struct CompetitionList {
    #[serde(default)]
    competitions: Vec<ApiCompetitionEntry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiCompetitionEntry {
    id: u32,
    code: Option<String>,
    name: String,
    area: Option<ApiArea>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiMatch {
    id: u32,
    utc_date: String,
    status: String,
    minute: Option<u16>,
    competition: ApiCompetition,
    area: Option<ApiArea>,
    home_team: ApiTeam,
    away_team: ApiTeam,
    #[serde(default)]
    score: Option<ApiScore>,
    #[serde(default)]
    goals: Option<Vec<ApiGoal>>,
    #[serde(default)]
    bookings: Option<Vec<ApiBooking>>,
    #[serde(default)]
    substitutions: Option<Vec<ApiSubstitution>>,
}

#[derive(Default, Deserialize)]
struct ApiScore {
    #[serde(rename = "fullTime", default)]
    full_time: Option<ApiScorePair>,
    #[serde(rename = "regularTime", default)]
    regular_time: Option<ApiScorePair>,
    #[serde(rename = "halfTime", default)]
    half_time: Option<ApiScorePair>,
}

#[derive(Default, Deserialize)]
struct ApiScorePair {
    home: Option<u16>,
    away: Option<u16>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiCompetition {
    id: u32,
    code: Option<String>,
    name: String,
}

#[derive(Deserialize)]
struct ApiArea {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiTeam {
    id: u32,
    name: String,
    short_name: Option<String>,
    tla: Option<String>,
    #[serde(default)]
    lineup: Option<Vec<ApiPlayer>>,
    #[serde(default)]
    bench: Option<Vec<ApiPlayer>>,
    #[serde(default)]
    statistics: Option<HashMap<String, Value>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiPlayer {
    name: String,
    position: Option<String>,
    shirt_number: Option<u8>,
}

#[derive(Deserialize)]
struct ApiEntity {
    id: Option<u32>,
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiGoal {
    minute: Option<u16>,
    injury_time: Option<u16>,
    team: Option<ApiEntity>,
    scorer: Option<ApiEntity>,
}

#[derive(Deserialize)]
struct ApiBooking {
    minute: Option<u16>,
    team: Option<ApiEntity>,
    player: Option<ApiEntity>,
    card: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiSubstitution {
    minute: Option<u16>,
    team: Option<ApiEntity>,
    player_out: Option<ApiEntity>,
    player_in: Option<ApiEntity>,
}

impl From<ApiMatch> for Fixture {
    fn from(match_data: ApiMatch) -> Self {
        let score_data = match_data.score.unwrap_or_default();
        let empty_stats = HashMap::new();
        let statistics = normalize_statistics(
            match_data
                .home_team
                .statistics
                .as_ref()
                .unwrap_or(&empty_stats),
            match_data
                .away_team
                .statistics
                .as_ref()
                .unwrap_or(&empty_stats),
        );
        let home_lineup = normalize_lineup(
            match_data.home_team.lineup.as_deref(),
            match_data.home_team.bench.as_deref(),
        );
        let away_lineup = normalize_lineup(
            match_data.away_team.lineup.as_deref(),
            match_data.away_team.bench.as_deref(),
        );
        let home = normalize_team(match_data.home_team);
        let away = normalize_team(match_data.away_team);
        let mut events = Vec::new();
        events.extend(
            match_data
                .goals
                .unwrap_or_default()
                .into_iter()
                .map(|goal| MatchEvent {
                    minute: minute_label(goal.minute, goal.injury_time),
                    kind: MatchEventKind::Goal,
                    team_code: team_code(goal.team.as_ref(), &home, &away),
                    description: goal
                        .scorer
                        .and_then(|scorer| scorer.name)
                        .unwrap_or_else(|| "Goal".to_owned()),
                }),
        );
        events.extend(
            match_data
                .bookings
                .unwrap_or_default()
                .into_iter()
                .map(|booking| {
                    let kind = if booking
                        .card
                        .as_deref()
                        .is_some_and(|card| card.contains("RED"))
                    {
                        MatchEventKind::RedCard
                    } else {
                        MatchEventKind::YellowCard
                    };
                    MatchEvent {
                        minute: minute_label(booking.minute, None),
                        kind,
                        team_code: team_code(booking.team.as_ref(), &home, &away),
                        description: booking
                            .player
                            .and_then(|player| player.name)
                            .unwrap_or_else(|| "Card".to_owned()),
                    }
                }),
        );
        events.extend(
            match_data
                .substitutions
                .unwrap_or_default()
                .into_iter()
                .map(|substitution| MatchEvent {
                    minute: minute_label(substitution.minute, None),
                    kind: MatchEventKind::Substitution,
                    team_code: team_code(substitution.team.as_ref(), &home, &away),
                    description: format!(
                        "{} for {}",
                        substitution
                            .player_in
                            .and_then(|player| player.name)
                            .unwrap_or_else(|| "Player".to_owned()),
                        substitution
                            .player_out
                            .and_then(|player| player.name)
                            .unwrap_or_else(|| "Player".to_owned())
                    ),
                }),
        );
        events.sort_by_key(|event| minute_value(&event.minute));

        let score = match score_data.full_time {
            Some(score) if score.home.is_some() || score.away.is_some() => score,
            _ => match score_data.regular_time {
                Some(score) if score.home.is_some() || score.away.is_some() => score,
                _ => score_data.half_time.unwrap_or_default(),
            },
        };
        Self {
            id: match_data.id,
            competition: Competition {
                id: match_data.competition.id,
                code: match_data.competition.code,
                name: match_data.competition.name,
                country: match_data
                    .area
                    .map(|area| area.name)
                    .unwrap_or_else(|| "International".to_owned()),
            },
            home,
            away,
            score: Score {
                home: score.home,
                away: score.away,
            },
            status: normalize_status(&match_data.status, match_data.minute),
            utc_date: match_data.utc_date,
            events,
            home_lineup,
            away_lineup,
            statistics,
        }
    }
}

fn normalize_team(team: ApiTeam) -> Team {
    let code = team
        .tla
        .filter(|code| !code.trim().is_empty())
        .map(|code| code.to_uppercase())
        .or_else(|| team.short_name.map(|name| initials(&name)))
        .unwrap_or_else(|| initials(&team.name));
    Team {
        id: team.id,
        name: team.name,
        code,
    }
}

fn initials(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|word| word.chars().next())
        .take(3)
        .flat_map(char::to_uppercase)
        .collect()
}

fn normalize_status(status: &str, minute: Option<u16>) -> MatchStatus {
    match status {
        "IN_PLAY" => MatchStatus::Live { minute },
        "PAUSED" => MatchStatus::HalfTime,
        "TIMED" | "SCHEDULED" => MatchStatus::Scheduled,
        "FINISHED" => MatchStatus::FullTime,
        other => MatchStatus::Delayed(other.to_owned()),
    }
}

fn normalize_lineup(
    lineup: Option<&[ApiPlayer]>,
    bench: Option<&[ApiPlayer]>,
) -> Vec<LineupPlayer> {
    lineup
        .unwrap_or_default()
        .iter()
        .map(|player| normalize_player(player, false))
        .chain(
            bench
                .unwrap_or_default()
                .iter()
                .map(|player| normalize_player(player, true)),
        )
        .collect()
}

fn normalize_player(player: &ApiPlayer, is_substitute: bool) -> LineupPlayer {
    LineupPlayer {
        name: player.name.clone(),
        position: player.position.clone(),
        shirt_number: player.shirt_number,
        is_substitute,
    }
}

fn normalize_statistics(
    home: &HashMap<String, Value>,
    away: &HashMap<String, Value>,
) -> Vec<MatchStatistic> {
    const KEYS: &[(&str, &str)] = &[
        ("ball_possession", "Possession"),
        ("shots", "Shots"),
        ("shots_on_goal", "Shots on target"),
        ("corner_kicks", "Corners"),
        ("fouls", "Fouls"),
        ("yellow_cards", "Yellow cards"),
        ("red_cards", "Red cards"),
    ];
    KEYS.iter()
        .filter_map(|(key, label)| {
            let home_value = home.get(*key)?;
            let away_value = away.get(*key)?;
            Some(MatchStatistic {
                name: (*label).to_owned(),
                home: format_stat(home_value, key),
                away: format_stat(away_value, key),
            })
        })
        .collect()
}

fn format_stat(value: &Value, key: &str) -> String {
    let text = value
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| value.to_string());
    if key == "ball_possession" && !text.ends_with('%') {
        format!("{text}%")
    } else {
        text
    }
}

fn team_code(team: Option<&ApiEntity>, home: &Team, away: &Team) -> String {
    match team {
        Some(team) if team.id == Some(home.id) => home.code.clone(),
        Some(team) if team.id == Some(away.id) => away.code.clone(),
        Some(team) => team
            .name
            .as_deref()
            .map(initials)
            .unwrap_or_else(|| "?".to_owned()),
        None => "?".to_owned(),
    }
}

fn minute_label(minute: Option<u16>, injury_time: Option<u16>) -> String {
    match (minute, injury_time) {
        (Some(minute), Some(injury)) if injury > 0 => format!("{minute}+{injury}'"),
        (Some(minute), _) => format!("{minute}'"),
        _ => "—".to_owned(),
    }
}

fn minute_value(minute: &str) -> u16 {
    minute
        .split(['+', '\''])
        .next()
        .and_then(|minute| minute.parse().ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn competition_catalog_decodes_account_competitions_and_areas() {
        let response: CompetitionList = serde_json::from_str(
            r#"{
              "competitions": [
                {"id": 2021, "code": "PL", "name": "Premier League", "area": {"name": "England"}},
                {"id": 2014, "name": "La Liga"}
              ]
            }"#,
        )
        .expect("catalog JSON");
        let first = &response.competitions[0];
        let second = &response.competitions[1];

        assert_eq!(first.id, 2021);
        assert_eq!(first.code.as_deref(), Some("PL"));
        assert_eq!(
            first.area.as_ref().map(|area| area.name.as_str()),
            Some("England")
        );
        assert!(second.code.is_none());
        assert!(second.area.is_none());
    }

    #[test]
    fn normalizes_live_match_events_lineups_and_statistics() {
        let response: MatchList = serde_json::from_str(
            r#"{
              "matches": [{
                "id": 330299,
                "utcDate": "2026-12-12T16:05:00Z",
                "status": "IN_PLAY",
                "minute": 67,
                "area": {"name": "England"},
                "competition": {"id": 2021, "code": "PL", "name": "Premier League"},
                "homeTeam": {
                  "id": 64, "name": "Liverpool", "shortName": "Liverpool", "tla": "LIV",
                  "lineup": [{"name": "Alisson", "position": "Goalkeeper", "shirtNumber": 1}],
                  "bench": [],
                  "statistics": {"ball_possession": 54, "shots": 12}
                },
                "awayTeam": {
                  "id": 65, "name": "Manchester City", "shortName": "Man City", "tla": "MCI",
                  "lineup": [], "bench": [],
                  "statistics": {"ball_possession": 46, "shots": 8}
                },
                "score": {"fullTime": {"home": 2, "away": 1}},
                "goals": [{
                  "minute": 62, "injuryTime": null,
                  "team": {"id": 64, "name": "Liverpool"},
                  "scorer": {"id": 1, "name": "Salah"}
                }],
                "bookings": [{
                  "minute": 38, "team": {"id": 65, "name": "Manchester City"},
                  "player": {"id": 2, "name": "Rodri"}, "card": "YELLOW"
                }],
                "substitutions": [{
                  "minute": 65, "team": {"id": 64, "name": "Liverpool"},
                  "playerOut": {"id": 3, "name": "Diaz"},
                  "playerIn": {"id": 4, "name": "Nunez"}
                }]
              }]
            }"#,
        )
        .expect("valid provider-shaped JSON");

        let fixtures: Vec<Fixture> = response.matches.into_iter().map(Fixture::from).collect();
        let fixture = &fixtures[0];
        assert!(matches!(
            fixture.status,
            MatchStatus::Live { minute: Some(67) }
        ));
        assert_eq!(fixture.score.home, Some(2));
        assert_eq!(fixture.home.code, "LIV");
        assert_eq!(fixture.events.len(), 3);
        assert_eq!(fixture.events[0].team_code, "MCI");
        assert_eq!(fixture.events[2].description, "Nunez for Diaz");
        assert_eq!(fixture.home_lineup[0].name, "Alisson");
        assert!(!fixture.home_lineup[0].is_substitute);
        assert_eq!(fixture.statistics[0].home, "54%");
    }

    #[test]
    fn normalizes_sparse_matches_without_inventing_scores_or_details() {
        let response: MatchList = serde_json::from_str(
            r#"{
              "matches": [{
                "id": 330300,
                "utcDate": "2026-12-13T16:05:00Z",
                "status": "SCHEDULED",
                "competition": {"id": 2021, "name": "Premier League"},
                "homeTeam": {
                  "id": 64, "name": "Liverpool", "tla": "LIV",
                  "lineup": null, "bench": null, "statistics": null
                },
                "awayTeam": {
                  "id": 65, "name": "Manchester City", "tla": "MCI",
                  "lineup": null, "bench": null, "statistics": null
                },
                "score": null, "goals": null, "bookings": null, "substitutions": null
              }]
            }"#,
        )
        .expect("valid sparse provider JSON");
        let fixture = Fixture::from(
            response
                .matches
                .into_iter()
                .next()
                .expect("one provider match"),
        );

        assert!(matches!(fixture.status, MatchStatus::Scheduled));
        assert_eq!(fixture.score.home, None);
        assert!(fixture.events.is_empty());
        assert!(fixture.home_lineup.is_empty());
        assert!(fixture.statistics.is_empty());
    }

    #[test]
    fn preserves_provider_statuses_that_are_not_playable_as_live() {
        assert!(matches!(
            normalize_status("POSTPONED", None),
            MatchStatus::Delayed(status) if status == "POSTPONED"
        ));
        assert!(matches!(
            normalize_status("FINISHED", Some(90)),
            MatchStatus::FullTime
        ));
    }

    #[test]
    fn provider_check_messages_do_not_contain_response_bodies_or_credentials() {
        let checks = [
            (ProviderCheck::Available, "reachable"),
            (ProviderCheck::AccessDenied, "rejected"),
            (ProviderCheck::RateLimited, "rate limit"),
            (
                ProviderCheck::HttpError(StatusCode::BAD_GATEWAY),
                "HTTP 502",
            ),
            (ProviderCheck::NetworkError, "Network request"),
        ];
        for (check, expected) in checks {
            assert!(check.message().contains(expected));
        }
        assert_eq!(
            ProviderCheck::from_status(StatusCode::UNAUTHORIZED),
            ProviderCheck::AccessDenied
        );
        assert_eq!(
            ProviderCheck::from_status(StatusCode::TOO_MANY_REQUESTS),
            ProviderCheck::RateLimited
        );
        assert_eq!(
            ProviderCheck::from_status(StatusCode::BAD_GATEWAY),
            ProviderCheck::HttpError(StatusCode::BAD_GATEWAY)
        );
    }

    #[test]
    fn invalid_token_header_error_does_not_echo_token_value() {
        let marker = "sensitive-marker";
        let error = token_header_value(&format!("{marker}\ninvalid"))
            .expect_err("newline is not valid in an HTTP header");
        assert!(!format!("{error:#}").contains(marker));
    }
}
