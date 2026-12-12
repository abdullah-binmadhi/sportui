use std::time::Duration;

use chrono::{NaiveDate, Utc};
use tokio::sync::mpsc;

use crate::{
    providers::football_data::{FootballDataClient, RateLimitError},
    storage::{CachedSnapshot, FixtureCache},
};

const POLL_INTERVAL: Duration = Duration::from_secs(60);
const QUIET_DAY_POLL_INTERVAL: Duration = Duration::from_secs(300);
const MIN_REQUEST_SPACING: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub enum DataCommand {
    SelectDate(NaiveDate),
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
    PreferencesFailed(String),
}

pub async fn run(
    client: Option<FootballDataClient>,
    cache: FixtureCache,
    initial_date: NaiveDate,
    mut commands: mpsc::Receiver<DataCommand>,
    updates: mpsc::Sender<DataUpdate>,
) {
    let mut date = initial_date;
    let mut last_snapshot = None;
    if let Some(client) = client {
        let mut next_allowed = tokio::time::Instant::now();
        let mut poll_interval = refresh(
            &client,
            &cache,
            date,
            &updates,
            &mut last_snapshot,
            &mut next_allowed,
        )
        .await;

        loop {
            tokio::select! {
                command = commands.recv() => match command {
                    Some(DataCommand::SelectDate(next_date)) => {
                        date = next_date;
                        last_snapshot = None;
                        poll_interval = refresh(
                            &client,
                            &cache,
                            date,
                            &updates,
                            &mut last_snapshot,
                            &mut next_allowed,
                        ).await;
                    }
                    Some(DataCommand::Refresh) => {
                        poll_interval = refresh(
                            &client,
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
                        &client,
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
        publish_demo_or_cache(date, &cache, &updates, &mut last_snapshot).await;
        while let Some(command) = commands.recv().await {
            match command {
                DataCommand::SelectDate(next_date) => {
                    date = next_date;
                    last_snapshot = None;
                    publish_demo_or_cache(date, &cache, &updates, &mut last_snapshot).await;
                }
                DataCommand::Refresh => {
                    publish_demo_or_cache(date, &cache, &updates, &mut last_snapshot).await;
                }
            }
        }
    }
}

async fn refresh(
    client: &FootballDataClient,
    cache: &FixtureCache,
    date: NaiveDate,
    updates: &mpsc::Sender<DataUpdate>,
    last_snapshot: &mut Option<CachedSnapshot>,
    next_allowed: &mut tokio::time::Instant,
) -> Duration {
    if let Err(error) = publish_cache(date, cache, updates, last_snapshot).await {
        let _ = updates
            .send(DataUpdate::Failed {
                date,
                message: format!("Could not read the local fixture cache: {error:#}"),
            })
            .await;
    }

    tokio::time::sleep_until(*next_allowed).await;
    *next_allowed = tokio::time::Instant::now() + MIN_REQUEST_SPACING;
    match client.matches_on(date).await {
        Ok(fixtures) => {
            let poll_interval = if date == Utc::now().date_naive()
                || fixtures.iter().any(|fixture| fixture.is_live())
            {
                POLL_INTERVAL
            } else {
                QUIET_DAY_POLL_INTERVAL
            };
            let snapshot = CachedSnapshot {
                fetched_at: Utc::now(),
                fixtures,
            };
            let warning = cache
                .save(date, snapshot.clone())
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
            let retry_after = error
                .downcast_ref::<RateLimitError>()
                .map(|error| error.retry_after);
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
            retry_after.unwrap_or(POLL_INTERVAL)
        }
    }
}

async fn publish_cache(
    date: NaiveDate,
    cache: &FixtureCache,
    updates: &mpsc::Sender<DataUpdate>,
    last_snapshot: &mut Option<CachedSnapshot>,
) -> anyhow::Result<()> {
    if let Some(snapshot) = cache.load(date).await? {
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
    cache: &FixtureCache,
    updates: &mpsc::Sender<DataUpdate>,
    last_snapshot: &mut Option<CachedSnapshot>,
) {
    match publish_cache(date, cache, updates, last_snapshot).await {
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
