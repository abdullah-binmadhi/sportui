use std::{
    collections::{HashMap, HashSet},
    error::Error,
    fmt,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow};
use chrono::{DateTime, Datelike, NaiveDate, NaiveDateTime, Utc};
use reqwest::{Client, StatusCode};
use serde::{Deserialize, de::DeserializeOwned};
use tokio::sync::Mutex;

use crate::domain::{Competition, Fixture, MatchEvent, MatchEventKind, MatchStatus, Score, Team};

const API_BASE: &str = "https://api.openligadb.de";
const SEASON_RELOAD_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Debug)]
pub struct RateLimitError {
    pub retry_after: Duration,
}

impl fmt::Display for RateLimitError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "OpenLigaDB rate limit reached; retry after {}s",
            self.retry_after.as_secs()
        )
    }
}

impl Error for RateLimitError {}

pub struct OpenLigaDbClient {
    client: Client,
    league: String,
    season: i32,
    available_leagues: Mutex<Option<Vec<ApiLeague>>>,
    season_matches: Mutex<Option<SeasonCache>>,
}

struct SeasonCache {
    league: String,
    matches: Vec<ApiMatch>,
    group_updates: HashMap<u32, Option<DateTime<Utc>>>,
    loaded_at: Instant,
}

impl OpenLigaDbClient {
    pub fn from_env() -> Result<Self> {
        let league = match std::env::var("OPENLIGADB_LEAGUE") {
            Ok(value) => value,
            Err(std::env::VarError::NotPresent) => "bl1".to_owned(),
            Err(error) => return Err(error).context("reading OPENLIGADB_LEAGUE"),
        };
        if league.is_empty()
            || !league
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        {
            return Err(anyhow!(
                "OPENLIGADB_LEAGUE must contain only ASCII letters, numbers, '-' or '_'"
            ));
        }
        let season = match std::env::var("OPENLIGADB_SEASON") {
            Ok(value) if value.len() == 4 && value.bytes().all(|byte| byte.is_ascii_digit()) => {
                value
                    .parse::<i32>()
                    .context("OPENLIGADB_SEASON must be a four-digit season start year")?
            }
            Ok(_) => {
                return Err(anyhow!(
                    "OPENLIGADB_SEASON must be a four-digit season start year"
                ));
            }
            Err(std::env::VarError::NotPresent) => current_season_start(),
            Err(error) => return Err(error).context("reading OPENLIGADB_SEASON"),
        };
        if !(1900..=9999).contains(&season) {
            return Err(anyhow!("OPENLIGADB_SEASON is outside the supported range"));
        }

        let client = Client::builder()
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("sportui/", env!("CARGO_PKG_VERSION")))
            .build()
            .context("building OpenLigaDB HTTP client")?;
        Ok(Self {
            client,
            league,
            season,
            available_leagues: Mutex::new(None),
            season_matches: Mutex::new(None),
        })
    }

    pub fn cache_key(&self) -> String {
        format!("openligadb:{}:{}", self.league, self.season)
    }

    pub fn cache_key_for(&self, competition_id: Option<u32>) -> String {
        competition_id
            .map(|id| format!("openligadb:competition-{id}:{}", self.season))
            .unwrap_or_else(|| self.cache_key())
    }

    pub fn source_label(&self) -> String {
        format!("OpenLigaDB {} {}", self.league, self.season)
    }

    pub async fn competitions(&self) -> Result<Vec<Competition>> {
        let mut available_leagues = self.available_leagues.lock().await;
        if available_leagues.is_none() {
            let leagues = self
                .get_json(&format!("{API_BASE}/getavailableleagues/{}", self.season))
                .await
                .context("loading available OpenLigaDB competitions")?;
            *available_leagues = Some(leagues);
        }
        let mut competitions: Vec<Competition> = available_leagues
            .as_ref()
            .into_iter()
            .flatten()
            .filter(|league| {
                is_in_scope_league(
                    league
                        .sport
                        .as_ref()
                        .and_then(|sport| sport.sport_name.as_deref()),
                    league.name.as_deref(),
                )
            })
            .filter_map(|league| {
                Some(Competition {
                    id: league.id?,
                    code: league.shortcut.clone(),
                    name: league.name.clone()?,
                    country: "Unknown".to_owned(),
                })
            })
            .collect();
        competitions.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(competitions)
    }

    pub async fn matches_on(
        &self,
        date: NaiveDate,
        competition_id: Option<u32>,
    ) -> Result<Vec<Fixture>> {
        let selected_league = if let Some(id) = competition_id {
            self.competitions()
                .await?
                .into_iter()
                .find(|competition| competition.id == id)
                .and_then(|competition| competition.code)
                .ok_or_else(|| anyhow!("selected OpenLigaDB competition is no longer available"))?
        } else {
            self.league.clone()
        };
        let mut cache = self.season_matches.lock().await;
        if cache.as_ref().is_none_or(|cached| {
            cached.league != selected_league || cached.loaded_at.elapsed() >= SEASON_RELOAD_INTERVAL
        }) {
            let matches: Vec<ApiMatch> = self
                .get_json(&format!(
                    "{API_BASE}/getmatchdata/{}/{}",
                    selected_league, self.season
                ))
                .await
                .context("loading the configured OpenLigaDB season")?;
            let group_updates = group_update_times(&matches);
            *cache = Some(SeasonCache {
                league: selected_league.clone(),
                matches,
                group_updates,
                loaded_at: Instant::now(),
            });
        }

        let cache = cache.as_mut().expect("season cache initialized");
        let target_groups: HashSet<u32> = cache
            .matches
            .iter()
            .filter(|game| {
                game.utc_date()
                    .is_some_and(|kickoff| kickoff.date_naive() == date)
            })
            .filter_map(|game| game.group.as_ref().map(|group| group.order_id))
            .collect();

        for group_id in target_groups {
            let remote_update: String = self
                .get_json(&format!(
                    "{API_BASE}/getlastchangedate/{}/{}/{}",
                    selected_league, self.season, group_id
                ))
                .await
                .with_context(|| format!("checking OpenLigaDB matchday {group_id}"))?;
            let remote_update = parse_datetime(&remote_update).ok_or_else(|| {
                anyhow!("OpenLigaDB returned an invalid update time for matchday {group_id}")
            })?;
            let previous_update = cache.group_updates.get(&group_id).copied().flatten();
            if previous_update.is_none_or(|previous| remote_update > previous) {
                let updated_matches: Vec<ApiMatch> = self
                    .get_json(&format!(
                        "{API_BASE}/getmatchdata/{}/{}/{}",
                        selected_league, self.season, group_id
                    ))
                    .await
                    .with_context(|| format!("refreshing OpenLigaDB matchday {group_id}"))?;
                cache.matches.retain(|game| {
                    game.group
                        .as_ref()
                        .is_none_or(|group| group.order_id != group_id)
                });
                cache.matches.extend(updated_matches);
                cache.group_updates.insert(group_id, Some(remote_update));
            }
        }

        let now = Utc::now();
        cache
            .matches
            .iter()
            .filter(|game| {
                game.utc_date()
                    .is_some_and(|kickoff| kickoff.date_naive() == date)
            })
            .map(|game| game.to_fixture(now))
            .collect()
    }

    pub async fn diagnose(&self) -> String {
        match self
            .get_json::<Vec<ApiLeague>>(&format!("{API_BASE}/getavailableleagues/{}", self.season))
            .await
        {
            Ok(leagues)
                if leagues
                    .iter()
                    .any(|league| league.shortcut.as_deref() == Some(self.league.as_str())) =>
            {
                let date = Utc::now().date_naive();
                match self.matches_on(date, None).await {
                    Ok(fixtures) => format!(
                        "OpenLigaDB reachable; {} {} returned {} fixtures for {date} UTC. Community data; live status is not confirmed.",
                        self.league,
                        self.season,
                        fixtures.len()
                    ),
                    Err(error) => format!(
                        "OpenLigaDB reachable, but fixture retrieval failed for {} {}: {error:#}.",
                        self.league, self.season
                    ),
                }
            }
            Ok(_) => format!(
                "OpenLigaDB reachable, but {} {} was not listed for this season.",
                self.league, self.season
            ),
            Err(_) => "OpenLigaDB network request failed; check connectivity, DNS, proxy, and TLS settings."
                .to_owned(),
        }
    }

    async fn get_json<T: DeserializeOwned>(&self, url: &str) -> Result<T> {
        let response = self
            .client
            .get(url)
            .send()
            .await
            .context("requesting OpenLigaDB API")?;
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
            return Err(anyhow!("OpenLigaDB returned HTTP {}", response.status()));
        }
        response
            .json()
            .await
            .context("decoding OpenLigaDB API response")
    }
}

fn is_football_sport(sport: &str) -> bool {
    let sport = sport.trim().to_lowercase();
    matches!(
        sport.as_str(),
        "fußball"
            | "frauenfußball"
            | "football"
            | "women's football"
            | "women football"
            | "soccer"
            | "women's soccer"
    )
}

fn is_in_scope_league(sport: Option<&str>, name: Option<&str>) -> bool {
    let is_real_competition = name.is_some_and(|name| {
        let name = name.trim().to_lowercase();
        !name.contains("test") && !name.contains("freundschaft") && !name.contains("friendly")
    });
    sport.is_some_and(is_football_sport) && is_real_competition
}

fn current_season_start() -> i32 {
    let today = Utc::now().date_naive();
    if today.month() >= 7 {
        today.year()
    } else {
        today.year() - 1
    }
}

fn group_update_times(matches: &[ApiMatch]) -> HashMap<u32, Option<DateTime<Utc>>> {
    let mut updates = HashMap::new();
    for game in matches {
        let Some(group_id) = game.group.as_ref().map(|group| group.order_id) else {
            continue;
        };
        let update = game.last_update.as_deref().and_then(parse_datetime);
        updates
            .entry(group_id)
            .and_modify(|previous: &mut Option<DateTime<Utc>>| {
                if update.is_some_and(|update| previous.is_none_or(|current| update > current)) {
                    *previous = update;
                }
            })
            .or_insert(update);
    }
    updates
}

fn parse_datetime(value: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|datetime| datetime.with_timezone(&Utc))
        // The API also emits offset-free change times; use them only for ordering.
        .or_else(|| {
            NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M:%S%.f")
                .ok()
                .map(|datetime| datetime.and_utc())
        })
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiLeague {
    #[serde(rename = "leagueId")]
    id: Option<u32>,
    #[serde(rename = "leagueName")]
    name: Option<String>,
    #[serde(rename = "leagueShortcut")]
    shortcut: Option<String>,
    #[serde(default)]
    sport: Option<ApiSport>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiSport {
    sport_name: Option<String>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiMatch {
    #[serde(rename = "matchID")]
    id: u32,
    #[serde(rename = "matchDateTimeUTC")]
    utc_kickoff: Option<String>,
    #[serde(rename = "matchDateTime")]
    kickoff: Option<String>,
    #[serde(rename = "leagueId")]
    league_id: u32,
    #[serde(rename = "leagueName")]
    league_name: Option<String>,
    #[serde(rename = "leagueShortcut")]
    league_shortcut: Option<String>,
    #[serde(rename = "matchIsFinished")]
    is_finished: bool,
    #[serde(rename = "matchResults")]
    results: Option<Vec<ApiResult>>,
    #[serde(rename = "goals")]
    goals: Option<Vec<ApiGoal>>,
    #[serde(rename = "group")]
    group: Option<ApiGroup>,
    #[serde(rename = "team1")]
    home: Option<ApiTeam>,
    #[serde(rename = "team2")]
    away: Option<ApiTeam>,
    #[serde(rename = "lastUpdateDateTime")]
    last_update: Option<String>,
}

impl ApiMatch {
    fn utc_date(&self) -> Option<DateTime<Utc>> {
        self.utc_kickoff
            .as_deref()
            .and_then(parse_datetime)
            .or_else(|| self.kickoff.as_deref().and_then(parse_datetime))
    }

    fn to_fixture(&self, now: DateTime<Utc>) -> Result<Fixture> {
        let kickoff = self
            .utc_date()
            .ok_or_else(|| anyhow!("OpenLigaDB match {} has no valid kickoff time", self.id))?;
        let home = self
            .home
            .as_ref()
            .ok_or_else(|| anyhow!("OpenLigaDB match {} has no home team", self.id))?
            .to_team();
        let away = self
            .away
            .as_ref()
            .ok_or_else(|| anyhow!("OpenLigaDB match {} has no away team", self.id))?
            .to_team();
        let result = select_result(self.results.as_deref());
        let score = result
            .map(|result| Score {
                home: result.home,
                away: result.away,
            })
            .unwrap_or(Score {
                home: None,
                away: None,
            });
        let status = if self.is_finished {
            MatchStatus::FullTime
        } else if kickoff > now {
            MatchStatus::Scheduled
        } else {
            MatchStatus::Delayed("STATUS UNKNOWN".to_owned())
        };
        let mut events: Vec<MatchEvent> = self
            .goals
            .as_deref()
            .unwrap_or_default()
            .iter()
            .map(|goal| MatchEvent {
                minute: goal
                    .minute
                    .map(|minute| format!("{minute}'"))
                    .unwrap_or_else(|| "—".to_owned()),
                kind: MatchEventKind::Goal,
                team_code: match goal.scoring_team_id {
                    Some(id) if id == home.id => home.code.clone(),
                    Some(id) if id == away.id => away.code.clone(),
                    _ => "?".to_owned(),
                },
                description: goal.name.clone().unwrap_or_else(|| "Goal".to_owned()),
            })
            .collect();
        events.sort_by_key(|event| {
            event
                .minute
                .split('\'')
                .next()
                .and_then(|minute| minute.parse::<u16>().ok())
                .unwrap_or_default()
        });

        Ok(Fixture {
            id: self.id,
            competition: Competition {
                id: self.league_id,
                code: self.league_shortcut.clone(),
                name: self
                    .league_name
                    .clone()
                    .or_else(|| self.league_shortcut.clone())
                    .unwrap_or_else(|| "Unknown competition".to_owned()),
                country: "Unknown".to_owned(),
            },
            home,
            away,
            score,
            status,
            utc_date: kickoff.to_rfc3339(),
            events,
            home_lineup: Vec::new(),
            away_lineup: Vec::new(),
            statistics: Vec::new(),
        })
    }
}

fn select_result(results: Option<&[ApiResult]>) -> Option<&ApiResult> {
    let results = results?;
    results
        .iter()
        .filter(|result| result.home.is_some() || result.away.is_some())
        .max_by_key(|result| match result.kind.as_deref() {
            Some("AfterPenalties") => (4, result.order_id),
            Some("AfterExtraTime") => (3, result.order_id),
            Some("After90Minutes") => (2, result.order_id),
            Some("HalfTime") => (1, result.order_id),
            _ => (0, result.order_id),
        })
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiResult {
    #[serde(rename = "pointsTeam1")]
    home: Option<u16>,
    #[serde(rename = "pointsTeam2")]
    away: Option<u16>,
    #[serde(rename = "resultOrderID")]
    order_id: i32,
    #[serde(rename = "resultTypeKind")]
    kind: Option<String>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiGoal {
    #[serde(rename = "matchMinute")]
    minute: Option<u16>,
    #[serde(rename = "scoringTeamId")]
    scoring_team_id: Option<u32>,
    #[serde(rename = "goalGetterName")]
    name: Option<String>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiGroup {
    #[serde(rename = "groupOrderID")]
    order_id: u32,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiTeam {
    #[serde(rename = "teamId")]
    id: u32,
    #[serde(rename = "teamName")]
    name: Option<String>,
    #[serde(rename = "shortName")]
    short_name: Option<String>,
    tla: Option<String>,
}

impl ApiTeam {
    fn to_team(&self) -> Team {
        let name = self
            .name
            .clone()
            .unwrap_or_else(|| "Unknown team".to_owned());
        let code = self
            .tla
            .as_deref()
            .filter(|code| !code.trim().is_empty())
            .map(str::to_uppercase)
            .or_else(|| {
                self.short_name
                    .as_deref()
                    .filter(|name| !name.trim().is_empty())
                    .map(initials)
            })
            .unwrap_or_else(|| initials(&name));
        Team {
            id: self.id,
            name,
            code,
        }
    }
}

fn initials(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|word| word.chars().next())
        .take(3)
        .flat_map(char::to_uppercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MATCH_JSON: &str = r#"{
      "matchID": 123,
      "matchDateTimeUTC": "2026-12-12T18:30:00Z",
      "leagueId": 1,
      "leagueName": "1. Bundesliga",
      "leagueShortcut": "bl1",
      "matchIsFinished": true,
      "matchResults": [
        {"pointsTeam1": 1, "pointsTeam2": 0, "resultOrderID": 1, "resultTypeKind": "HalfTime"},
        {"pointsTeam1": 2, "pointsTeam2": 1, "resultOrderID": 2, "resultTypeKind": "After90Minutes"}
      ],
      "goals": [{"matchMinute": 67, "scoringTeamId": 11, "goalGetterName": "Player"}],
      "group": {"groupOrderID": 15},
      "team1": {"teamId": 11, "teamName": "Home United", "tla": "HOM"},
      "team2": {"teamId": 12, "teamName": "Away City", "shortName": "Away"}
    }"#;

    #[test]
    fn decodes_competition_catalog_entries() {
        let league: ApiLeague = serde_json::from_str(
            r#"{"leagueId": 1, "leagueName": "1. Bundesliga", "leagueShortcut": "bl1", "sport": {"sportId": 1, "sportName": "Fußball"}}"#,
        )
        .expect("league catalog JSON");

        assert_eq!(league.id, Some(1));
        assert_eq!(league.name.as_deref(), Some("1. Bundesliga"));
        assert_eq!(league.shortcut.as_deref(), Some("bl1"));
        assert!(
            league
                .sport
                .as_ref()
                .and_then(|sport| sport.sport_name.as_deref())
                .is_some_and(is_football_sport)
        );
    }

    #[test]
    fn catalog_filter_includes_womens_football_but_excludes_test_and_other_sports() {
        assert!(is_football_sport("Fußball"));
        assert!(is_football_sport("Frauenfußball"));
        assert!(!is_football_sport("Eishockey"));
        assert!(!is_football_sport("American Football"));
        assert!(!is_football_sport("Test"));
        assert!(is_in_scope_league(
            Some("Frauenfußball"),
            Some("Frauen-Bundesliga")
        ));
        assert!(!is_in_scope_league(Some("Eishockey"), Some("DEL")));
        assert!(!is_in_scope_league(Some("Fußball"), Some("Testliga")));
        assert!(!is_in_scope_league(
            Some("Fußball"),
            Some("Freundschafts-und Testspiele")
        ));
        assert!(!is_in_scope_league(None, Some("Unclassified league")));
    }

    #[test]
    fn normalizes_finished_result_and_goals_without_inventing_live_status() {
        let game: ApiMatch = serde_json::from_str(MATCH_JSON).expect("provider JSON");
        let fixture = game
            .to_fixture(
                DateTime::parse_from_rfc3339("2026-12-12T19:00:00Z")
                    .expect("valid time")
                    .with_timezone(&Utc),
            )
            .expect("normalized fixture");

        assert!(matches!(fixture.status, MatchStatus::FullTime));
        assert_eq!(fixture.score.home, Some(2));
        assert_eq!(fixture.home.code, "HOM");
        assert_eq!(fixture.away.code, "A");
        assert_eq!(fixture.events[0].team_code, "HOM");
        assert_eq!(fixture.events[0].description, "Player");
        assert!(fixture.home_lineup.is_empty());
        assert!(fixture.statistics.is_empty());
    }

    #[test]
    fn labels_in_progress_unknown_when_source_does_not_confirm_live_status() {
        let mut game: ApiMatch = serde_json::from_str(MATCH_JSON).expect("provider JSON");
        game.is_finished = false;
        let kickoff = DateTime::parse_from_rfc3339("2026-12-12T19:00:00Z")
            .expect("valid time")
            .with_timezone(&Utc);

        let fixture = game.to_fixture(kickoff).expect("normalized fixture");
        assert!(matches!(
            fixture.status,
            MatchStatus::Delayed(ref status) if status == "STATUS UNKNOWN"
        ));
    }

    #[test]
    fn only_a_future_unfinished_match_is_marked_scheduled() {
        let mut game: ApiMatch = serde_json::from_str(MATCH_JSON).expect("provider JSON");
        game.is_finished = false;
        let now = DateTime::parse_from_rfc3339("2026-12-12T17:00:00Z")
            .expect("valid time")
            .with_timezone(&Utc);

        let fixture = game.to_fixture(now).expect("normalized fixture");
        assert!(matches!(fixture.status, MatchStatus::Scheduled));
    }

    #[test]
    fn picks_full_time_over_half_time_results() {
        let game: ApiMatch = serde_json::from_str(MATCH_JSON).expect("provider JSON");
        let result = select_result(game.results.as_deref()).expect("final result");
        assert_eq!(result.home, Some(2));
        assert_eq!(result.away, Some(1));
    }

    #[test]
    fn parses_openligadb_naive_change_timestamps_for_ordering() {
        assert_eq!(
            parse_datetime("2026-12-11T22:24:45.097"),
            Some(
                DateTime::parse_from_rfc3339("2026-12-11T22:24:45.097Z")
                    .expect("valid timestamp")
                    .with_timezone(&Utc)
            )
        );
    }
}
