use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chrono::{NaiveDate, Utc};
use tokio::sync::mpsc;

use crate::{
    providers::{
        DataProvider, FOOTBALL_DATA_CACHE_KEY,
        api_football::{ApiFootballClient, DEFAULT_POLL_INTERVAL, STALE_SNAPSHOT_TTL},
    },
    storage::{CachedSnapshot, FixtureCache},
};

const MIN_REQUEST_SPACING: Duration = Duration::from_secs(10);
const MAX_LIVE_BACKOFF: Duration = Duration::from_secs(60 * 60);
pub const API_FOOTBALL_LIVE_CACHE_KEY: &str = "api-football:live";

#[derive(Debug)]
pub enum DataCommand {
    SelectDate(NaiveDate),
    SelectCompetition(Option<u32>),
    Refresh,
}

#[derive(Debug)]
pub enum DataUpdate {
    LiveSnapshot {
        fixtures: Vec<crate::domain::Fixture>,
        fetched_at: chrono::DateTime<Utc>,
        from_cache: bool,
        warning: Option<String>,
    },
    LiveFailed(String),
    Snapshot {
        date: NaiveDate,
        snapshot: CachedSnapshot,
        from_cache: bool,
        warning: Option<String>,
    },
    Failed {
        date: NaiveDate,
        message: String,
    },
    Demo {
        date: NaiveDate,
    },
    Competitions(Vec<crate::domain::Competition>),
    CompetitionsFailed(String),
    PreferencesFailed(String),
}

pub async fn run_live(
    provider: ApiFootballClient,
    cache: FixtureCache,
    updates: mpsc::Sender<DataUpdate>,
) {
    let date = Utc::now().date_naive();
    match cache.load(API_FOOTBALL_LIVE_CACHE_KEY, date).await {
        Ok(Some(snapshot)) if snapshot_is_recent(snapshot.fetched_at) => {
            if updates
                .send(DataUpdate::LiveSnapshot {
                    fixtures: snapshot.fixtures,
                    fetched_at: snapshot.fetched_at,
                    from_cache: true,
                    warning: None,
                })
                .await
                .is_err()
            {
                return;
            }
        }
        Ok(_) => {}
        Err(error) => {
            if updates
                .send(DataUpdate::LiveFailed(format!(
                    "Could not read the saved live snapshot: {error:#}"
                )))
                .await
                .is_err()
            {
                return;
            }
        }
    }

    let mut consecutive_failures = 0u32;
    loop {
        match provider.live_fixtures().await {
            Ok(fixtures) => {
                consecutive_failures = 0;
                let fetched_at = Utc::now();
                let snapshot = CachedSnapshot {
                    fetched_at,
                    fixtures: fixtures.clone(),
                };
                let warning = cache
                    .save(
                        API_FOOTBALL_LIVE_CACHE_KEY,
                        fetched_at.date_naive(),
                        snapshot,
                    )
                    .await
                    .err()
                    .map(|error| format!("Live data loaded, but snapshot save failed: {error:#}"));
                if updates
                    .send(DataUpdate::LiveSnapshot {
                        fixtures,
                        fetched_at,
                        from_cache: false,
                        warning,
                    })
                    .await
                    .is_err()
                {
                    return;
                }
                tokio::time::sleep(DEFAULT_POLL_INTERVAL).await;
            }
            Err(error) => {
                consecutive_failures = consecutive_failures.saturating_add(1);
                let retry_after = ApiFootballClient::rate_limit_retry_after(&error);
                if updates
                    .send(DataUpdate::LiveFailed(format!("{error:#}")))
                    .await
                    .is_err()
                {
                    return;
                }
                tokio::time::sleep(live_retry_delay(consecutive_failures, retry_after)).await;
            }
        }
    }
}

fn snapshot_is_recent(fetched_at: chrono::DateTime<Utc>) -> bool {
    Utc::now()
        .signed_duration_since(fetched_at)
        .to_std()
        .is_ok_and(|age| age <= STALE_SNAPSHOT_TTL)
}

fn live_retry_delay(failures: u32, retry_after: Option<Duration>) -> Duration {
    if let Some(retry_after) = retry_after {
        return retry_after.max(DEFAULT_POLL_INTERVAL);
    }
    let shift = failures.saturating_sub(1).min(8);
    let base_seconds = DEFAULT_POLL_INTERVAL
        .as_secs()
        .saturating_mul(1u64 << shift)
        .min(MAX_LIVE_BACKOFF.as_secs());
    let jitter_millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_millis()
        % 30_000;
    Duration::from_secs(base_seconds)
        .saturating_add(Duration::from_millis(u64::from(jitter_millis)))
        .min(MAX_LIVE_BACKOFF)
}

pub async fn run(
    provider: Option<DataProvider>,
    cache: FixtureCache,
    initial_date: NaiveDate,
    mut commands: mpsc::Receiver<DataCommand>,
    updates: mpsc::Sender<DataUpdate>,
) {
    let mut date = initial_date;
    let mut competition_id = None;
    let mut last_snapshot = None;
    if let Some(provider) = provider {
        let mut next_allowed = tokio::time::Instant::now();
        let mut poll_interval = refresh(
            &provider,
            competition_id,
            &cache,
            date,
            &updates,
            &mut last_snapshot,
            &mut next_allowed,
        )
        .await;
        tokio::time::sleep_until(next_allowed).await;
        next_allowed = tokio::time::Instant::now() + MIN_REQUEST_SPACING;
        match provider.competitions().await {
            Ok(competitions) => {
                let _ = updates.send(DataUpdate::Competitions(competitions)).await;
            }
            Err(error) => {
                let _ = updates
                    .send(DataUpdate::CompetitionsFailed(format!(
                        "Could not load competition catalog: {error:#}"
                    )))
                    .await;
            }
        }

        loop {
            tokio::select! {
                command = commands.recv() => match command {
                    Some(DataCommand::SelectDate(next_date)) => {
                        date = next_date;
                        last_snapshot = None;
                        poll_interval = refresh(
                            &provider,
                            competition_id,
                            &cache,
                            date,
                            &updates,
                            &mut last_snapshot,
                            &mut next_allowed,
                        ).await;
                    }
                    Some(DataCommand::SelectCompetition(next_competition_id)) => {
                        competition_id = next_competition_id;
                        last_snapshot = None;
                        poll_interval = refresh(
                            &provider,
                            competition_id,
                            &cache,
                            date,
                            &updates,
                            &mut last_snapshot,
                            &mut next_allowed,
                        ).await;
                    }
                    Some(DataCommand::Refresh) => {
                        poll_interval = refresh(
                            &provider,
                            competition_id,
                            &cache,
                            date,
                            &updates,
                            &mut last_snapshot,
                            &mut next_allowed,
                        ).await;
                    }
                    None => break,
                },
                _ = tokio::time::sleep(poll_interval) => {
                    poll_interval = refresh(
                        &provider,
                        competition_id,
                        &cache,
                        date,
                        &updates,
                        &mut last_snapshot,
                        &mut next_allowed,
                    ).await;
                }
            }
        }
    } else {
        publish_demo_or_cache(
            date,
            FOOTBALL_DATA_CACHE_KEY,
            &cache,
            &updates,
            &mut last_snapshot,
        )
        .await;
        while let Some(command) = commands.recv().await {
            match command {
                DataCommand::SelectDate(next_date) => {
                    date = next_date;
                    last_snapshot = None;
                    publish_demo_or_cache(
                        date,
                        FOOTBALL_DATA_CACHE_KEY,
                        &cache,
                        &updates,
                        &mut last_snapshot,
                    )
                    .await;
                }
                DataCommand::SelectCompetition(_) => {
                    publish_demo_or_cache(
                        date,
                        FOOTBALL_DATA_CACHE_KEY,
                        &cache,
                        &updates,
                        &mut last_snapshot,
                    )
                    .await;
                }
                DataCommand::Refresh => {
                    publish_demo_or_cache(
                        date,
                        FOOTBALL_DATA_CACHE_KEY,
                        &cache,
                        &updates,
                        &mut last_snapshot,
                    )
                    .await;
                }
            }
        }
    }
}

async fn refresh(
    provider: &DataProvider,
    competition_id: Option<u32>,
    cache: &FixtureCache,
    date: NaiveDate,
    updates: &mpsc::Sender<DataUpdate>,
    last_snapshot: &mut Option<CachedSnapshot>,
    next_allowed: &mut tokio::time::Instant,
) -> Duration {
    let cache_key = provider.cache_key_for(competition_id);
    if let Err(error) = publish_cache(date, &cache_key, cache, updates, last_snapshot).await {
        let _ = updates
            .send(DataUpdate::Failed {
                date,
                message: format!("Could not read the local fixture cache: {error:#}"),
            })
            .await;
    }

    tokio::time::sleep_until(*next_allowed).await;
    *next_allowed = tokio::time::Instant::now() + MIN_REQUEST_SPACING;
    match provider.matches_on(date, competition_id).await {
        Ok(fixtures) => {
            let poll_interval = provider.poll_interval(date, &fixtures);
            let snapshot = CachedSnapshot {
                fetched_at: Utc::now(),
                fixtures,
            };
            let warning = cache
                .save(&cache_key, date, snapshot.clone())
                .await
                .err()
                .map(|error| format!("Live data loaded, but cache save failed: {error:#}"));
            *last_snapshot = Some(snapshot.clone());
            let _ = updates
                .send(DataUpdate::Snapshot {
                    date,
                    snapshot,
                    from_cache: false,
                    warning,
                })
                .await;
            poll_interval
        }
        Err(error) => {
            let retry_after = provider.rate_limit_retry_after(&error);
            if let Some(retry_after) = retry_after {
                *next_allowed = tokio::time::Instant::now() + retry_after.max(MIN_REQUEST_SPACING);
            }
            if last_snapshot.is_none() {
                let _ = updates
                    .send(DataUpdate::Failed {
                        date,
                        message: format!("{error:#}"),
                    })
                    .await;
            } else {
                let _ = updates
                    .send(DataUpdate::Failed {
                        date,
                        message: format!("Refresh failed; keeping cached data: {error:#}"),
                    })
                    .await;
            }
            retry_after.unwrap_or_else(|| {
                provider.poll_interval(
                    date,
                    last_snapshot
                        .as_ref()
                        .map_or(&[][..], |snapshot| snapshot.fixtures.as_slice()),
                )
            })
        }
    }
}

async fn publish_cache(
    date: NaiveDate,
    cache_key: &str,
    cache: &FixtureCache,
    updates: &mpsc::Sender<DataUpdate>,
    last_snapshot: &mut Option<CachedSnapshot>,
) -> anyhow::Result<()> {
    if let Some(snapshot) = cache.load(cache_key, date).await? {
        *last_snapshot = Some(snapshot.clone());
        updates
            .send(DataUpdate::Snapshot {
                date,
                snapshot,
                from_cache: true,
                warning: None,
            })
            .await
            .map_err(|_| anyhow::anyhow!("UI data receiver has closed"))?;
    }
    Ok(())
}

async fn publish_demo_or_cache(
    date: NaiveDate,
    cache_key: &str,
    cache: &FixtureCache,
    updates: &mpsc::Sender<DataUpdate>,
    last_snapshot: &mut Option<CachedSnapshot>,
) {
    match publish_cache(date, cache_key, cache, updates, last_snapshot).await {
        Ok(()) if last_snapshot.is_none() => {
            let _ = updates.send(DataUpdate::Demo { date }).await;
        }
        Ok(()) => {}
        Err(error) => {
            let _ = updates
                .send(DataUpdate::Failed {
                    date,
                    message: format!("Could not read the local fixture cache: {error:#}"),
                })
                .await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_live_snapshot_must_be_recent_and_not_from_the_future() {
        let now = Utc::now();
        assert!(snapshot_is_recent(now));
        assert!(!snapshot_is_recent(
            now - chrono::Duration::from_std(STALE_SNAPSHOT_TTL).expect("valid TTL")
                - chrono::Duration::seconds(1)
        ));
        assert!(!snapshot_is_recent(now + chrono::Duration::seconds(1)));
    }

    #[test]
    fn live_retries_back_off_with_a_cap_and_honor_retry_after() {
        let first = live_retry_delay(1, None);
        assert!(first >= DEFAULT_POLL_INTERVAL);
        assert!(first < DEFAULT_POLL_INTERVAL + Duration::from_secs(30));
        assert_eq!(live_retry_delay(20, None), MAX_LIVE_BACKOFF);
        assert_eq!(
            live_retry_delay(1, Some(Duration::from_secs(2 * 60 * 60))),
            Duration::from_secs(2 * 60 * 60)
        );
    }
}
