use std::{collections::HashSet, time::Duration};

use anyhow::{Context, Result};
use chrono::{DateTime, Days, NaiveDate, Utc};
use crossterm::event::{
    Event, EventStream, KeyCode, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
};
use futures_util::StreamExt;
use ratatui::Frame;
use tokio::sync::mpsc;

use crate::{
    domain::{DataFreshness, Fixture, MatchStatus, today_utc},
    mock,
    providers::football_data::FootballDataClient,
    providers::stream::{EnvironmentStreamProvider, StreamProvider, StreamResolution},
    service::{self, DataCommand, DataUpdate},
    storage::{DisplayTimezone, FixtureCache, Preferences, PreferencesStore},
    ui,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Home,
    Fixtures,
    MatchCenter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overlay {
    Help,
    Search,
    Reminder,
}

pub struct App {
    pub fixtures: Vec<Fixture>,
    pub selected: usize,
    pub screen: Screen,
    pub overlay: Option<Overlay>,
    pub freshness: DataFreshness,
    pub current_date: NaiveDate,
    pub last_updated: Option<chrono::DateTime<chrono::Utc>>,
    pub provider_message: Option<String>,
    pub stream_message: Option<String>,
    pub preference_message: Option<String>,
    pub reminder_alert: Option<String>,
    pub search_input: String,
    pub search_query: String,
    pub preferences: Preferences,
    pub competition_filter: Option<u32>,
    pub team_filter: Option<u32>,
    pub show_lineups: bool,
    pub should_quit: bool,
    demo_mode: bool,
    has_provider_data: bool,
    stream_provider: EnvironmentStreamProvider,
    fired_reminders: HashSet<u32>,
}

impl Default for App {
    fn default() -> Self {
        Self {
            fixtures: mock::fixtures(),
            selected: 0,
            screen: Screen::Home,
            overlay: None,
            freshness: DataFreshness::Demo,
            current_date: today_utc(),
            last_updated: None,
            provider_message: None,
            stream_message: None,
            preference_message: None,
            reminder_alert: None,
            search_input: String::new(),
            search_query: String::new(),
            preferences: Preferences::default(),
            competition_filter: None,
            team_filter: None,
            show_lineups: false,
            should_quit: false,
            demo_mode: true,
            has_provider_data: false,
            stream_provider: EnvironmentStreamProvider::default(),
            fired_reminders: HashSet::new(),
        }
    }
}

impl App {
    pub async fn run(mut self, terminal: &mut ratatui::DefaultTerminal) -> Result<()> {
        let client = FootballDataClient::from_env()?;
        self.stream_provider = EnvironmentStreamProvider::from_env()?;
        let preferences = PreferencesStore::new()?;
        self.preferences = preferences.load().await?;
        self.demo_mode = client.is_none();
        if client.is_some() {
            self.fixtures.clear();
            self.freshness = DataFreshness::Loading;
        }

        let cache = FixtureCache::new()?;
        let (command_sender, command_receiver) = mpsc::channel(8);
        let (update_sender, mut update_receiver) = mpsc::channel(8);
        let (preferences_sender, mut preferences_receiver) = mpsc::channel(16);
        let preferences_updates = update_sender.clone();
        let preferences_task = tokio::spawn(async move {
            let mut last_error = None;
            while let Some(value) = preferences_receiver.recv().await {
                if let Err(error) = preferences.save(value).await {
                    let message = format!("Could not save preferences: {error:#}");
                    last_error = Some(anyhow::anyhow!(message.clone()));
                    let _ = preferences_updates.try_send(DataUpdate::PreferencesFailed(message));
                }
            }
            match last_error {
                Some(error) => Err(error),
                None => Ok(()),
            }
        });
        let initial_date = self.current_date;
        tokio::spawn(service::run(
            client,
            cache,
            initial_date,
            command_receiver,
            update_sender,
        ));

        let mut events = EventStream::new();
        let mut ticker = tokio::time::interval(Duration::from_secs(1));
        while !self.should_quit {
            terminal.draw(|frame| self.draw(frame))?;
            tokio::select! {
                event = events.next() => {
                    match event {
                        Some(Ok(event)) => self.handle_event(event, &command_sender, &preferences_sender),
                        Some(Err(error)) => return Err(error).context("reading terminal event"),
                        None => self.should_quit = true,
                    }
                }
                update = update_receiver.recv() => {
                    if let Some(update) = update {
                        self.handle_update(update);
                    }
                }
                _ = ticker.tick() => self.check_reminders(),
            }
        }

        drop(preferences_sender);
        preferences_task
            .await
            .context("waiting for preferences persistence")??;
        Ok(())
    }

    fn draw(&self, frame: &mut Frame<'_>) {
        ui::render(frame, self);
    }

    fn handle_event(
        &mut self,
        event: Event,
        commands: &mpsc::Sender<DataCommand>,
        preferences: &mpsc::Sender<Preferences>,
    ) {
        match event {
            Event::Key(key) if key.kind == KeyEventKind::Press => {
                if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
                    self.should_quit = true;
                    return;
                }
                if self.overlay == Some(Overlay::Help) {
                    self.overlay = None;
                    return;
                }
                if self.overlay == Some(Overlay::Search) {
                    self.handle_search_key(key.code);
                    return;
                }
                if self.overlay == Some(Overlay::Reminder) {
                    self.overlay = None;
                    self.reminder_alert = None;
                    return;
                }

                match key.code {
                    KeyCode::Esc => self.screen = Screen::Home,
                    KeyCode::Char('q') => self.should_quit = true,
                    KeyCode::Char('?') => self.overlay = Some(Overlay::Help),
                    KeyCode::Char('/') => {
                        self.search_input = self.search_query.clone();
                        self.overlay = Some(Overlay::Search);
                    }
                    KeyCode::Char('h') | KeyCode::Char('1') => self.screen = Screen::Home,
                    KeyCode::Char('f') | KeyCode::Char('2') => self.screen = Screen::Fixtures,
                    KeyCode::Char('r') => self.refresh(commands),
                    KeyCode::Char('d') if self.demo_mode => self.cycle_demo_state(),
                    KeyCode::Char('c') => self.cycle_competition(),
                    KeyCode::Char('t') => self.cycle_team(),
                    KeyCode::Char('[') => self.change_date(-1, commands),
                    KeyCode::Char(']') => self.change_date(1, commands),
                    KeyCode::Char('v') => self.show_lineups = !self.show_lineups,
                    KeyCode::Char('l') => {
                        self.preferences.live_only = !self.preferences.live_only;
                        self.selected = 0;
                        self.save_preferences(preferences);
                    }
                    KeyCode::Char('o') => {
                        self.preferences.followed_only = !self.preferences.followed_only;
                        self.selected = 0;
                        self.save_preferences(preferences);
                    }
                    KeyCode::Char('y') => self.toggle_team_follow(true, preferences),
                    KeyCode::Char('Y') => self.toggle_team_follow(false, preferences),
                    KeyCode::Char('C') => self.toggle_competition_follow(preferences),
                    KeyCode::Char('z') => {
                        self.preferences.timezone = match self.preferences.timezone {
                            DisplayTimezone::Local => DisplayTimezone::Utc,
                            DisplayTimezone::Utc => DisplayTimezone::Local,
                        };
                        self.save_preferences(preferences);
                    }
                    KeyCode::Char('m') => self.toggle_reminder(preferences),
                    KeyCode::Char('b') if self.screen == Screen::MatchCenter => {
                        self.open_stream_page();
                    }
                    KeyCode::Up | KeyCode::Char('k') => self.move_selection(-1),
                    KeyCode::Down | KeyCode::Char('j') => self.move_selection(1),
                    KeyCode::Enter => self.screen = Screen::MatchCenter,
                    _ => {}
                }
            }
            Event::Mouse(mouse) => match mouse.kind {
                MouseEventKind::ScrollUp => self.move_selection(-1),
                MouseEventKind::ScrollDown => self.move_selection(1),
                MouseEventKind::Down(MouseButton::Left)
                    if matches!(self.screen, Screen::Home | Screen::Fixtures) =>
                {
                    self.screen = Screen::MatchCenter;
                }
                _ => {}
            },
            _ => {}
        }
    }

    fn handle_update(&mut self, update: DataUpdate) {
        match update {
            DataUpdate::Snapshot {
                date,
                snapshot,
                from_cache,
                warning,
            } if date == self.current_date => {
                self.fixtures = snapshot.fixtures;
                self.last_updated = Some(snapshot.fetched_at);
                self.freshness = if self.fixtures.is_empty() {
                    DataFreshness::Empty
                } else if from_cache {
                    DataFreshness::Cached
                } else {
                    DataFreshness::Fresh
                };
                self.provider_message = warning;
                self.stream_message = None;
                self.demo_mode = false;
                self.has_provider_data = true;
                self.selected = 0;
                self.retain_valid_filters();
            }
            DataUpdate::Failed { date, message } if date == self.current_date => {
                if self.has_provider_data {
                    self.freshness = DataFreshness::Cached;
                } else {
                    self.fixtures.clear();
                    self.freshness = DataFreshness::ApiError;
                }
                self.provider_message = Some(message);
            }
            DataUpdate::Demo { date } if date == self.current_date => {
                self.fixtures = mock::fixtures_on(date);
                self.freshness = DataFreshness::Demo;
                self.provider_message = None;
                self.demo_mode = true;
                self.has_provider_data = false;
                self.selected = 0;
                self.retain_valid_filters();
            }
            DataUpdate::PreferencesFailed(message) => {
                self.preference_message = Some(message);
            }
            DataUpdate::Snapshot { .. } | DataUpdate::Failed { .. } | DataUpdate::Demo { .. } => {}
        }
    }

    fn handle_search_key(&mut self, key: KeyCode) {
        match key {
            KeyCode::Esc => {
                self.search_input = String::new();
                self.overlay = None;
            }
            KeyCode::Enter => {
                self.search_query = self.search_input.trim().to_owned();
                self.search_input.clear();
                self.selected = 0;
                self.overlay = None;
            }
            KeyCode::Backspace => {
                self.search_input.pop();
            }
            KeyCode::Char(character) => self.search_input.push(character),
            _ => {}
        }
    }

    fn save_preferences(&mut self, preferences: &mpsc::Sender<Preferences>) {
        if let Err(error) = preferences.try_send(self.preferences.clone()) {
            self.preference_message = Some(match error {
                mpsc::error::TrySendError::Full(_) => {
                    "Settings queue is busy; preference change was not saved.".to_owned()
                }
                mpsc::error::TrySendError::Closed(_) => {
                    "Settings worker stopped; preference change was not saved.".to_owned()
                }
            });
        }
    }

    fn toggle_team_follow(&mut self, follow_home: bool, preferences: &mpsc::Sender<Preferences>) {
        let Some(fixture) = self.selected_fixture() else {
            return;
        };
        let (id, name) = if follow_home {
            (fixture.home.id, fixture.home.name.clone())
        } else {
            (fixture.away.id, fixture.away.name.clone())
        };
        toggle_id(&mut self.preferences.followed_teams, id);
        self.preference_message = Some(format!("Updated followed team: {name}."));
        self.save_preferences(preferences);
        self.selected = 0;
    }

    fn toggle_competition_follow(&mut self, preferences: &mpsc::Sender<Preferences>) {
        let Some(fixture) = self.selected_fixture() else {
            return;
        };
        let id = fixture.competition.id;
        let name = fixture.competition.name.clone();
        toggle_id(&mut self.preferences.followed_competitions, id);
        self.preference_message = Some(format!("Updated followed competition: {name}."));
        self.save_preferences(preferences);
        self.selected = 0;
    }

    fn toggle_reminder(&mut self, preferences: &mpsc::Sender<Preferences>) {
        let Some(fixture) = self.selected_fixture() else {
            self.preference_message =
                Some("Select a fixture before setting a reminder.".to_owned());
            return;
        };
        if !matches!(fixture.status, MatchStatus::Scheduled) {
            self.preference_message =
                Some("Reminders are available for scheduled matches only.".to_owned());
            return;
        }
        let id = fixture.id;
        let name = format!("{} vs {}", fixture.home.name, fixture.away.name);
        let enabled = if self.preferences.reminders.contains(&id) {
            self.preferences
                .reminders
                .retain(|reminder| *reminder != id);
            false
        } else {
            let kickoff = DateTime::parse_from_rfc3339(&fixture.utc_date)
                .map(|date| date.with_timezone(&Utc));
            if !kickoff.is_ok_and(|kickoff| kickoff > Utc::now()) {
                self.preference_message =
                    Some("Cannot set a reminder for a past or invalid kickoff time.".to_owned());
                return;
            }
            self.preferences.reminders.push(id);
            true
        };
        self.preference_message = Some(if enabled {
            format!("Kickoff reminder set: {name}.")
        } else {
            format!("Kickoff reminder removed: {name}.")
        });
        self.save_preferences(preferences);
    }

    fn check_reminders(&mut self) {
        if self.overlay.is_some() {
            return;
        }
        let now = Utc::now();
        let due = self.fixtures.iter().find_map(|fixture| {
            if !self.preferences.reminders.contains(&fixture.id)
                || self.fired_reminders.contains(&fixture.id)
                || !matches!(
                    fixture.status,
                    MatchStatus::Scheduled | MatchStatus::Live { .. }
                )
            {
                return None;
            }
            let kickoff = DateTime::parse_from_rfc3339(&fixture.utc_date)
                .ok()?
                .with_timezone(&Utc);
            let elapsed = now.signed_duration_since(kickoff);
            (elapsed >= chrono::Duration::zero() && elapsed <= chrono::Duration::minutes(2)).then(
                || {
                    (
                        fixture.id,
                        format!("Kickoff: {} vs {}", fixture.home.name, fixture.away.name),
                    )
                },
            )
        });
        if let Some((id, message)) = due {
            self.fired_reminders.insert(id);
            self.reminder_alert = Some(message);
            self.overlay = Some(Overlay::Reminder);
        }
    }

    fn refresh(&mut self, commands: &mpsc::Sender<DataCommand>) {
        self.freshness = DataFreshness::Loading;
        self.provider_message = None;
        self.send_command(commands, DataCommand::Refresh);
    }

    fn change_date(&mut self, days: i64, commands: &mpsc::Sender<DataCommand>) {
        let next_date = if days < 0 {
            self.current_date
                .checked_sub_days(Days::new(days.unsigned_abs()))
        } else {
            self.current_date.checked_add_days(Days::new(days as u64))
        };
        let Some(next_date) = next_date else {
            self.provider_message = Some("Date is outside the supported range.".to_owned());
            return;
        };

        self.current_date = next_date;
        self.selected = 0;
        self.fixtures.clear();
        self.last_updated = None;
        self.has_provider_data = false;
        self.competition_filter = None;
        self.team_filter = None;
        self.freshness = DataFreshness::Loading;
        self.provider_message = None;
        self.stream_message = None;
        self.send_command(commands, DataCommand::SelectDate(next_date));
    }

    fn send_command(&mut self, commands: &mpsc::Sender<DataCommand>, command: DataCommand) {
        if let Err(error) = commands.try_send(command) {
            self.provider_message = Some(match error {
                mpsc::error::TrySendError::Full(_) => {
                    "Provider request queue is busy; wait for the current refresh.".to_owned()
                }
                mpsc::error::TrySendError::Closed(_) => {
                    "Provider worker stopped; restart SportUI to reconnect.".to_owned()
                }
            });
        }
    }

    fn cycle_demo_state(&mut self) {
        self.freshness = match self.freshness {
            DataFreshness::Demo => DataFreshness::Cached,
            DataFreshness::Cached => DataFreshness::Offline,
            DataFreshness::Offline => DataFreshness::ApiError,
            DataFreshness::ApiError => DataFreshness::Empty,
            DataFreshness::Empty | DataFreshness::Fresh | DataFreshness::Loading => {
                DataFreshness::Demo
            }
        };
    }

    fn cycle_competition(&mut self) {
        self.stream_message = None;
        let mut competitions: Vec<_> = self
            .fixtures
            .iter()
            .map(|fixture| (fixture.competition.id, fixture.competition.name.clone()))
            .collect();
        competitions.sort_by(|left, right| left.1.cmp(&right.1));
        competitions.dedup_by_key(|competition| competition.0);
        self.competition_filter = next_filter(
            competitions.iter().map(|(id, _)| *id).collect(),
            self.competition_filter,
        );
        self.team_filter = None;
        self.selected = 0;
    }

    fn cycle_team(&mut self) {
        self.stream_message = None;
        let mut teams: Vec<_> = self
            .fixtures
            .iter()
            .filter(|fixture| {
                self.competition_filter
                    .is_none_or(|id| fixture.competition.id == id)
            })
            .flat_map(|fixture| {
                [
                    (fixture.home.id, fixture.home.name.clone()),
                    (fixture.away.id, fixture.away.name.clone()),
                ]
            })
            .collect();
        teams.sort_by(|left, right| left.1.cmp(&right.1));
        teams.dedup_by_key(|team| team.0);
        self.team_filter = next_filter(teams.iter().map(|(id, _)| *id).collect(), self.team_filter);
        self.selected = 0;
    }

    fn retain_valid_filters(&mut self) {
        let competitions: Vec<u32> = self
            .fixtures
            .iter()
            .map(|fixture| fixture.competition.id)
            .collect();
        if self
            .competition_filter
            .is_some_and(|id| !competitions.contains(&id))
        {
            self.competition_filter = None;
        }
        let teams: Vec<u32> = self
            .fixtures
            .iter()
            .flat_map(|fixture| [fixture.home.id, fixture.away.id])
            .collect();
        if self.team_filter.is_some_and(|id| !teams.contains(&id)) {
            self.team_filter = None;
        }
    }

    pub fn visible_fixtures(&self) -> Vec<&Fixture> {
        let query = self.search_query.to_lowercase();
        self.fixtures
            .iter()
            .filter(|fixture| {
                self.competition_filter
                    .is_none_or(|id| fixture.competition.id == id)
                    && self
                        .team_filter
                        .is_none_or(|id| fixture.home.id == id || fixture.away.id == id)
                    && (!self.preferences.live_only || fixture.is_live())
                    && (!self.preferences.followed_only || self.is_followed(fixture))
                    && (query.is_empty()
                        || fixture.home.name.to_lowercase().contains(&query)
                        || fixture.home.code.to_lowercase().contains(&query)
                        || fixture.away.name.to_lowercase().contains(&query)
                        || fixture.away.code.to_lowercase().contains(&query)
                        || fixture.competition.name.to_lowercase().contains(&query)
                        || fixture.competition.country.to_lowercase().contains(&query))
            })
            .collect()
    }

    fn is_followed(&self, fixture: &Fixture) -> bool {
        self.preferences
            .followed_teams
            .iter()
            .any(|id| *id == fixture.home.id || *id == fixture.away.id)
            || self
                .preferences
                .followed_competitions
                .contains(&fixture.competition.id)
    }

    pub fn fixture_status_label(&self, fixture: &Fixture) -> String {
        if matches!(fixture.status, MatchStatus::Scheduled)
            && let Ok(date) = DateTime::parse_from_rfc3339(&fixture.utc_date)
        {
            return match self.preferences.timezone {
                DisplayTimezone::Local => date
                    .with_timezone(&chrono::Local)
                    .format("%H:%M %Z")
                    .to_string(),
                DisplayTimezone::Utc => date.with_timezone(&Utc).format("%H:%M UTC").to_string(),
            };
        }
        fixture.status_label()
    }

    pub fn kickoff_countdown(&self, fixture: &Fixture) -> Option<String> {
        if !matches!(fixture.status, MatchStatus::Scheduled) {
            return None;
        }
        let kickoff = DateTime::parse_from_rfc3339(&fixture.utc_date)
            .ok()?
            .with_timezone(&Utc);
        let remaining = kickoff.signed_duration_since(Utc::now());
        if remaining <= chrono::Duration::zero() {
            return None;
        }
        let minutes = remaining.num_minutes();
        Some(if minutes < 1 {
            "in <1m".to_owned()
        } else if minutes < 60 {
            format!("in {minutes}m")
        } else {
            format!("in {}h {}m", minutes / 60, minutes % 60)
        })
    }

    pub fn has_reminder(&self, fixture: &Fixture) -> bool {
        self.preferences.reminders.contains(&fixture.id)
    }

    fn move_selection(&mut self, direction: isize) {
        let fixtures = self.visible_fixtures();
        if fixtures.is_empty() {
            self.selected = 0;
            self.stream_message = None;
            return;
        }
        let last = fixtures.len() - 1;
        let next = if direction < 0 {
            self.selected.saturating_sub(1)
        } else {
            (self.selected + 1).min(last)
        };
        if next != self.selected {
            self.stream_message = None;
            self.selected = next;
        }
    }

    pub fn selected_fixture(&self) -> Option<&Fixture> {
        self.visible_fixtures().get(self.selected).copied()
    }

    pub fn is_demo_mode(&self) -> bool {
        self.demo_mode
    }

    pub fn stream_resolution(&self, fixture: &Fixture) -> StreamResolution<'_> {
        self.stream_provider.resolve(fixture)
    }

    fn open_stream_page(&mut self) {
        let Some(fixture) = self.selected_fixture() else {
            self.stream_message =
                Some("Select a match before opening its provider page.".to_owned());
            return;
        };
        let resolution = self.stream_provider.resolve(fixture);
        let Some(url) = resolution.page().cloned() else {
            self.stream_message = Some(resolution.message().to_owned());
            return;
        };
        self.stream_message = match crate::playback::open_official_page(&url) {
            Ok(()) => {
                Some("Requested opening the provider page in your system browser.".to_owned())
            }
            Err(error) => Some(format!("Could not open provider page: {error:#}")),
        };
    }
}

fn toggle_id(ids: &mut Vec<u32>, id: u32) {
    if ids.contains(&id) {
        ids.retain(|value| *value != id);
    } else {
        ids.push(id);
    }
}

fn next_filter(values: Vec<u32>, current: Option<u32>) -> Option<u32> {
    if values.is_empty() {
        return None;
    }
    match current.and_then(|selected| values.iter().position(|value| *value == selected)) {
        Some(index) if index + 1 < values.len() => Some(values[index + 1]),
        Some(_) => None,
        None => Some(values[0]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_states_cover_stale_and_failure_conditions_then_recover() {
        let mut app = App::default();
        let expected = [
            DataFreshness::Cached,
            DataFreshness::Offline,
            DataFreshness::ApiError,
            DataFreshness::Empty,
            DataFreshness::Demo,
        ];

        for state in expected {
            app.cycle_demo_state();
            assert_eq!(app.freshness, state);
            assert_eq!(
                app.freshness.fixtures_visible(),
                state != DataFreshness::Empty
            );
        }
        assert!(app.freshness.fixtures_visible());
    }

    #[test]
    fn selection_stays_within_available_fixtures() {
        let mut app = App::default();
        app.move_selection(-1);
        assert_eq!(app.selected, 0);

        for _ in 0..app.fixtures.len() + 2 {
            app.move_selection(1);
        }
        assert_eq!(app.selected, app.fixtures.len() - 1);
    }

    #[test]
    fn selection_is_safe_when_fixture_list_is_empty() {
        let mut app = App::default();
        app.fixtures.clear();
        app.selected = 0;
        app.move_selection(1);
        assert_eq!(app.selected, 0);
        assert!(app.selected_fixture().is_none());
    }

    #[test]
    fn competition_and_team_filters_can_be_cycled() {
        let mut app = App::default();
        app.cycle_competition();
        assert!(app.competition_filter.is_some());
        assert!(
            app.visible_fixtures()
                .iter()
                .all(|fixture| { Some(fixture.competition.id) == app.competition_filter })
        );

        app.cycle_team();
        assert!(app.team_filter.is_some());
        assert!(app.visible_fixtures().iter().all(|fixture| {
            Some(fixture.home.id) == app.team_filter || Some(fixture.away.id) == app.team_filter
        }));
    }

    #[test]
    fn update_for_another_date_does_not_replace_current_matches() {
        let mut app = App::default();
        let fixture_count = app.fixtures.len();
        let other_date = app.current_date.succ_opt().expect("next date");
        app.handle_update(DataUpdate::Failed {
            date: other_date,
            message: "not current".to_owned(),
        });
        assert_eq!(app.fixtures.len(), fixture_count);
        assert_eq!(app.freshness, DataFreshness::Demo);
    }

    #[test]
    fn failed_refresh_keeps_provider_snapshot_marked_as_cached() {
        let mut app = App::default();
        let date = app.current_date;
        app.handle_update(DataUpdate::Snapshot {
            date,
            snapshot: crate::storage::CachedSnapshot {
                fetched_at: chrono::Utc::now(),
                fixtures: mock::fixtures_on(date),
            },
            from_cache: true,
            warning: None,
        });
        let fixture_count = app.fixtures.len();

        app.handle_update(DataUpdate::Failed {
            date,
            message: "provider unavailable".to_owned(),
        });

        assert_eq!(app.freshness, DataFreshness::Cached);
        assert_eq!(app.fixtures.len(), fixture_count);
        assert!(app.provider_message.is_some());
    }

    #[test]
    fn browser_shortcut_without_configured_link_reports_unavailable() {
        let mut app = App {
            screen: Screen::MatchCenter,
            ..App::default()
        };
        let (commands, _) = mpsc::channel(1);
        let (preferences, _) = mpsc::channel(1);

        app.handle_event(
            Event::Key(crossterm::event::KeyEvent::new(
                KeyCode::Char('b'),
                KeyModifiers::NONE,
            )),
            &commands,
            &preferences,
        );

        assert!(
            app.stream_message
                .as_deref()
                .is_some_and(|message| message.starts_with("No stream available"))
        );
    }

    #[test]
    fn browser_shortcut_is_contextual_to_match_center() {
        let mut app = App::default();
        let (commands, _) = mpsc::channel(1);
        let (preferences, _) = mpsc::channel(1);

        app.handle_event(
            Event::Key(crossterm::event::KeyEvent::new(
                KeyCode::Char('b'),
                KeyModifiers::NONE,
            )),
            &commands,
            &preferences,
        );

        assert!(app.stream_message.is_none());
    }

    #[test]
    fn search_live_and_followed_filters_compose() {
        let mut app = App {
            search_query: "liverpool".to_owned(),
            preferences: Preferences {
                followed_teams: vec![64],
                live_only: true,
                followed_only: true,
                ..Preferences::default()
            },
            ..App::default()
        };

        let visible = app.visible_fixtures();
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].home.name, "Liverpool");

        app.search_query = "arsenal".to_owned();
        assert!(app.visible_fixtures().is_empty());
    }

    #[test]
    fn scheduled_status_uses_saved_timezone_and_shows_countdown() {
        let app = App {
            preferences: Preferences {
                timezone: DisplayTimezone::Utc,
                ..Preferences::default()
            },
            ..App::default()
        };
        let mut fixture = mock::fixtures()[2].clone();
        fixture.utc_date = (Utc::now() + chrono::Duration::minutes(75)).to_rfc3339();

        assert!(app.fixture_status_label(&fixture).ends_with("UTC"));
        assert!(
            app.kickoff_countdown(&fixture)
                .is_some_and(|countdown| countdown.starts_with("in 1h"))
        );

        fixture.utc_date = (Utc::now() - chrono::Duration::minutes(1)).to_rfc3339();
        assert!(app.kickoff_countdown(&fixture).is_none());
    }

    #[test]
    fn follow_action_persists_the_selected_team() {
        let mut app = App::default();
        let (preferences, mut preference_receiver) = mpsc::channel(1);

        app.toggle_team_follow(true, &preferences);

        assert!(app.preferences.followed_teams.contains(&64));
        assert!(
            preference_receiver
                .try_recv()
                .expect("preferences save")
                .followed_teams
                .contains(&64)
        );
    }

    #[test]
    fn kickoff_reminder_alerts_once() {
        let mut app = App::default();
        let fixture = &mut app.fixtures[2];
        fixture.utc_date = Utc::now().to_rfc3339();
        app.preferences.reminders.push(fixture.id);

        app.check_reminders();
        assert_eq!(app.overlay, Some(Overlay::Reminder));
        assert!(app.reminder_alert.is_some());

        app.overlay = None;
        app.reminder_alert = None;
        app.check_reminders();
        assert!(app.reminder_alert.is_none());
    }
}
