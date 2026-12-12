use std::{collections::HashSet, error::Error, fmt, time::Duration};

use anyhow::{Context, Result, anyhow};
use chrono::{DateTime, Utc};
use reqwest::{Client, StatusCode};
use serde::Deserialize;

use crate::domain::{Competition, Fixture, MatchStatus, Score, Team};

const API_BASE: &str = "https://v3.football.api-sports.io";
pub const DEFAULT_POLL_INTERVAL: Duration = Duration::from_secs(15 * 60);
pub const STALE_SNAPSHOT_TTL: Duration = Duration::from_secs(30 * 60);

#[derive(Debug)]
pub struct RateLimitError {
    pub retry_after: Duration,
}

impl fmt::Display for RateLimitError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "API-Football rate limit reached; retry after {}s",
            self.retry_after.as_secs()
        )
    }
}

impl Error for RateLimitError {}

pub struct ApiFootballClient {
    client: Client,
    base_url: String,
}

impl ApiFootballClient {
    pub fn from_env() -> Result<Option<Self>> {
        let Some(key) = std::env::var_os("API_FOOTBALL_KEY") else {
            return Ok(None);
        };
        let key = key
            .into_string()
            .map_err(|_| anyhow!("API_FOOTBALL_KEY is not valid UTF-8"))?;
        let key = key.trim();
        if key.is_empty() {
            return Err(anyhow!("API_FOOTBALL_KEY is set but empty"));
        }

        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(
            "x-apisports-key",
            reqwest::header::HeaderValue::from_str(key)
                .context("API_FOOTBALL_KEY contains invalid header characters")?,
        );
        let client = Client::builder()
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("sportui/", env!("CARGO_PKG_VERSION")))
            .default_headers(headers)
            .build()
            .context("building API-Football HTTP client")?;
        Ok(Some(Self {
            client,
            base_url: API_BASE.to_owned(),
        }))
    }

    pub async fn live_fixtures(&self) -> Result<Vec<Fixture>> {
        let response = self
            .client
            .get(format!("{}/fixtures", self.base_url))
            .query(&[("live", "all")])
            .send()
            .await
            .context("requesting API-Football live fixtures")?;

        if response.status() == StatusCode::TOO_MANY_REQUESTS {
            let retry_after = response
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(DEFAULT_POLL_INTERVAL.as_secs());
            return Err(RateLimitError {
                retry_after: Duration::from_secs(retry_after),
            }
            .into());
        }
        if !response.status().is_success() {
            return Err(anyhow!(
                "API-Football returned HTTP {}; check API_FOOTBALL_KEY and account access",
                response.status()
            ));
        }

        let payload: LiveResponse = response
            .json()
            .await
            .context("decoding API-Football live fixtures")?;
        if !payload.errors.is_null()
            && payload.errors != serde_json::json!({})
            && payload.errors != serde_json::json!([])
        {
            return Err(anyhow!(
                "API-Football returned provider errors; check credentials, quota, and API access"
            ));
        }

        let mut fixtures: Vec<Fixture> = payload
            .response
            .into_iter()
            .map(Fixture::try_from)
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .filter(Fixture::is_live)
            .collect();
        fixtures.sort_by(|left, right| left.utc_date.cmp(&right.utc_date));
        let mut fixture_ids = HashSet::with_capacity(fixtures.len());
        fixtures.retain(|fixture| fixture_ids.insert(fixture.id));
        Ok(fixtures)
    }

    pub fn rate_limit_retry_after(error: &anyhow::Error) -> Option<Duration> {
        error
            .downcast_ref::<RateLimitError>()
            .map(|error| error.retry_after)
    }

    #[cfg(test)]
    fn with_base_url(base_url: String) -> Result<Self> {
        Ok(Self {
            client: Client::builder()
                .timeout(Duration::from_secs(2))
                .build()
                .context("building test API-Football HTTP client")?,
            base_url,
        })
    }
}

#[derive(Deserialize)]
struct LiveResponse {
    #[serde(default)]
    errors: serde_json::Value,
    #[serde(default)]
    response: Vec<ApiFixture>,
}

#[derive(Deserialize)]
struct ApiFixture {
    fixture: ApiFixtureInfo,
    league: ApiLeague,
    teams: ApiTeams,
    goals: ApiGoals,
}

#[derive(Deserialize)]
struct ApiFixtureInfo {
    id: u64,
    date: String,
    status: ApiStatus,
}

#[derive(Deserialize)]
struct ApiStatus {
    short: String,
    elapsed: Option<u16>,
}

#[derive(Deserialize)]
struct ApiLeague {
    id: u32,
    name: String,
    country: Option<String>,
}

#[derive(Deserialize)]
struct ApiTeams {
    home: ApiTeam,
    away: ApiTeam,
}

#[derive(Deserialize)]
struct ApiTeam {
    id: u32,
    name: String,
    #[serde(default)]
    code: Option<String>,
}

#[derive(Deserialize)]
struct ApiGoals {
    home: Option<u16>,
    away: Option<u16>,
}

impl TryFrom<ApiFixture> for Fixture {
    type Error = anyhow::Error;

    fn try_from(value: ApiFixture) -> Result<Self> {
        let fixture_id = u32::try_from(value.fixture.id)
            .context("API-Football fixture ID exceeds SportUI's supported range")?;
        let utc_date = DateTime::parse_from_rfc3339(&value.fixture.date)
            .map(|date| date.with_timezone(&Utc).to_rfc3339())
            .with_context(|| format!("invalid date for API-Football fixture {fixture_id}"))?;

        Ok(Self {
            id: fixture_id,
            competition: Competition {
                id: value.league.id,
                code: None,
                name: value.league.name,
                country: value
                    .league
                    .country
                    .filter(|country| !country.is_empty())
                    .unwrap_or_else(|| "Unknown".to_owned()),
            },
            home: map_team(value.teams.home),
            away: map_team(value.teams.away),
            score: Score {
                home: value.goals.home,
                away: value.goals.away,
            },
            status: map_status(&value.fixture.status.short, value.fixture.status.elapsed),
            utc_date,
            events: Vec::new(),
            home_lineup: Vec::new(),
            away_lineup: Vec::new(),
            statistics: Vec::new(),
        })
    }
}

fn map_team(team: ApiTeam) -> Team {
    Team {
        id: team.id,
        name: team.name,
        code: team.code.unwrap_or_default(),
    }
}

fn map_status(short: &str, minute: Option<u16>) -> MatchStatus {
    match short {
        "1H" | "2H" | "ET" | "P" | "LIVE" => MatchStatus::Live { minute },
        "HT" => MatchStatus::HalfTime,
        "FT" | "AET" | "PEN" => MatchStatus::FullTime,
        "NS" | "TBD" => MatchStatus::Scheduled,
        status => MatchStatus::Delayed(status.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };

    #[test]
    fn maps_provider_confirmed_live_and_non_live_statuses() {
        for status in ["1H", "2H", "ET", "P", "LIVE"] {
            assert!(matches!(
                map_status(status, Some(77)),
                MatchStatus::Live { minute: Some(77) }
            ));
        }
        assert!(matches!(map_status("HT", None), MatchStatus::HalfTime));
        for status in ["BT", "INT"] {
            assert!(matches!(
                map_status(status, None),
                MatchStatus::Delayed(ref value) if value == status
            ));
        }
        for status in ["FT", "AET", "PEN"] {
            assert!(matches!(map_status(status, None), MatchStatus::FullTime));
        }
        assert!(matches!(
            map_status("PST", None),
            MatchStatus::Delayed(ref status) if status == "PST"
        ));
    }

    #[test]
    fn rejects_partial_live_fixture_payloads() {
        let payload = r#"{"errors":[],"response":[{"fixture":{"id":12}}]}"#;
        assert!(serde_json::from_str::<LiveResponse>(payload).is_err());
    }

    #[tokio::test]
    async fn requests_global_live_fixtures_and_normalizes_the_response() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind test server");
        let address = listener.local_addr().expect("server address");
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept request");
            let mut request = [0; 2048];
            let size = stream.read(&mut request).expect("read request");
            let request = String::from_utf8_lossy(&request[..size]);
            assert!(request.starts_with("GET /fixtures?live=all "));

            let body = r#"{"errors":[],"response":[
                {"fixture":{"id":987,"date":"2026-12-12T10:00:00+00:00","status":{"short":"2H","elapsed":63}},"league":{"id":39,"name":"Premier League","country":"England"},"teams":{"home":{"id":1,"name":"Arsenal","code":"ARS"},"away":{"id":2,"name":"Everton","code":"EVE"}},"goals":{"home":2,"away":1}},
                {"fixture":{"id":987,"date":"2026-12-12T10:00:00+00:00","status":{"short":"2H","elapsed":63}},"league":{"id":39,"name":"Premier League","country":"England"},"teams":{"home":{"id":1,"name":"Arsenal","code":"ARS"},"away":{"id":2,"name":"Everton","code":"EVE"}},"goals":{"home":2,"away":1}},
                {"fixture":{"id":989,"date":"2026-12-12T10:00:00+00:00","status":{"short":"1H","elapsed":7}},"league":{"id":140,"name":"La Liga","country":"Spain"},"teams":{"home":{"id":3,"name":"Girona","code":"GIR"},"away":{"id":4,"name":"Sevilla","code":"SEV"}},"goals":{"home":0,"away":0}},
                {"fixture":{"id":988,"date":"2026-12-12T10:00:00+00:00","status":{"short":"SUSP","elapsed":63}},"league":{"id":39,"name":"Premier League","country":"England"},"teams":{"home":{"id":1,"name":"Arsenal","code":"ARS"},"away":{"id":2,"name":"Everton","code":"EVE"}},"goals":{"home":2,"away":1}}
            ]}"#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            )
            .expect("write response");
        });

        let client =
            ApiFootballClient::with_base_url(format!("http://{address}")).expect("test client");
        let fixtures = client.live_fixtures().await.expect("live fixtures");
        server.join().expect("test server");

        assert_eq!(fixtures.len(), 2);
        assert_eq!(fixtures[0].competition.name, "Premier League");
        assert_eq!(fixtures[0].home.name, "Arsenal");
        assert_eq!(fixtures[0].score.home, Some(2));
        assert_eq!(fixtures[1].competition.name, "La Liga");
        assert!(matches!(
            fixtures[0].status,
            MatchStatus::Live { minute: Some(63) }
        ));
    }

    #[tokio::test]
    async fn exposes_provider_retry_after_header() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind test server");
        let address = listener.local_addr().expect("server address");
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept request");
            let mut request = [0; 1024];
            let _ = stream.read(&mut request).expect("read request");
            write!(
                stream,
                "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 47\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .expect("write rate limit response");
        });

        let client =
            ApiFootballClient::with_base_url(format!("http://{address}")).expect("test client");
        let error = client
            .live_fixtures()
            .await
            .expect_err("rate limit should fail");
        server.join().expect("test server");

        assert_eq!(
            ApiFootballClient::rate_limit_retry_after(&error),
            Some(Duration::from_secs(47))
        );
    }
}
