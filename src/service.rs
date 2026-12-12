use std::time::Duration;

use chrono::{NaiveDate, Utc};
use tokio::sync::mpsc;

use crate::{
    providers::{DataProvider, FOOTBALL_DATA_CACHE_KEY},
    storage::{CachedSnapshot, FixtureCache},
};

const MIN_REQUEST_SPACING: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub enum DataCommand {
    SelectDate(NaiveDate),
    SelectCompetition(Option<u32>),
    Refresh,
}

#[derive(Debug)]
pub enum DataUpdate {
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
