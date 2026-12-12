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
    providers::stream::{EnvironmentStreamProvider, StreamProvider, StreamResolution},
    providers::{DataProvider, FOOTBALL_DATA_CACHE_KEY},
    service::{self, DataCommand, DataUpdate},
    storage::{
        CommentaryLanguage, DisplayTimezone, FixtureCache, Preferences, PreferencesStore,
        UpdateMode,
    },
    ui,
    updates::{self, AvailableUpdate, InstallEvent, InstallState, UpdateCheckResult},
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
    WatchOptions,
    Reminder,
    Competitions,
    Updates,
    Settings,
    Welcome,
    FirstRun,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MatchFilter {
    #[default]
    All,
    Live,
    Scheduled,
    Finished,
    Other,
}

impl MatchFilter {
    fn next(self) -> Self {
        match self {
            Self::All => Self::Live,
            Self::Live => Self::Scheduled,
            Self::Scheduled => Self::Finished,
            Self::Finished => Self::Other,
            Self::Other => Self::All,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All statuses",
            Self::Live => "Live",
            Self::Scheduled => "Scheduled",
            Self::Finished => "Finished",
            Self::Other => "Other status",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Live => "live",
            Self::Scheduled => "scheduled",
            Self::Finished => "finished",
            Self::Other => "other",
        }
    }

    fn matches(self, fixture: &Fixture) -> bool {
        match self {
            Self::All => true,
            Self::Live => fixture.is_live(),
            Self::Scheduled => matches!(fixture.status, MatchStatus::Scheduled),
            Self::Finished => matches!(fixture.status, MatchStatus::FullTime),
            Self::Other => matches!(fixture.status, MatchStatus::Delayed(_)),
        }
    }
}

pub struct App {
    pub fixtures: Vec<Fixture>,
    pub selected: usize,
    pub screen: Screen,
    pub overlay: Option<Overlay>,
    pub freshness: DataFreshness,
    pub current_date: NaiveDate,
    pub data_source: String,
    pub last_updated: Option<chrono::DateTime<chrono::Utc>>,
    pub provider_message: Option<String>,
    pub stream_message: Option<String>,
    pub preference_message: Option<String>,
    pub reminder_alert: Option<String>,
    pub search_input: String,
    pub search_query: String,
    pub watch_provider_index: usize,
    pub watch_region_editing: bool,
    pub watch_region_input: String,
    pub watch_message: Option<String>,
    pub competitions: Vec<crate::domain::Competition>,
    pub competition_catalog_loading: bool,
    pub competition_catalog_error: Option<String>,
    pub live_fixtures: Vec<Fixture>,
    pub live_updated_at: Option<chrono::DateTime<chrono::Utc>>,
    pub live_feed_enabled: bool,
    pub live_feed_stale: bool,
    pub live_feed_message: Option<String>,
    pub preferences: Preferences,
    pub update_available: Option<AvailableUpdate>,
    pub update_check_pending: bool,
    pub update_install_state: Option<updates::InstallState>,
    pub update_progress: (usize, Option<usize>),
    pub settings_query: String,
    pub settings_index: usize,
    update_check_generation: u64,
    pub competition_filter: Option<u32>,
    pub team_filter: Option<u32>,
    pub match_filter: MatchFilter,
    pub competition_picker_index: usize,
    competition_selection_requires_fetch: bool,
    pub show_lineups: bool,
    pub should_quit: bool,
    live_feed_selected: bool,
    demo_mode: bool,
    has_provider_data: bool,
    update_plan: Option<updates::InstallPlan>,
    update_cancel: Option<tokio::sync::oneshot::Sender<()>>,
    staged_update_cleanup: StagedUpdateCleanup,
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
            data_source: "football-data.org v4".to_owned(),
            last_updated: None,
            provider_message: None,
            stream_message: None,
            preference_message: None,
            reminder_alert: None,
            search_input: String::new(),
            search_query: String::new(),
            watch_provider_index: 0,
            watch_region_editing: false,
            watch_region_input: String::new(),
            watch_message: None,
            competitions: mock::fixtures()
                .into_iter()
                .map(|fixture| fixture.competition)
                .fold(Vec::new(), |mut competitions, competition| {
                    if !competitions
                        .iter()
                        .any(|entry: &crate::domain::Competition| entry.id == competition.id)
                    {
                        competitions.push(competition);
                    }
                    competitions
                }),
            competition_catalog_loading: false,
            competition_catalog_error: None,
            live_fixtures: Vec::new(),
            live_updated_at: None,
            live_feed_enabled: false,
            live_feed_stale: false,
            live_feed_message: Some(
                "Set API_FOOTBALL_KEY to enable account-wide confirmed live fixtures.".to_owned(),
            ),
            preferences: Preferences::default(),
            update_available: None,
            update_check_pending: false,
            update_install_state: None,
            update_progress: (0, None),
            settings_query: String::new(),
            settings_index: 0,
            update_check_generation: 0,
            competition_filter: None,
            team_filter: None,
            match_filter: MatchFilter::All,
            competition_picker_index: 0,
            competition_selection_requires_fetch: false,
            show_lineups: false,
            should_quit: false,
            live_feed_selected: false,
            demo_mode: true,
            has_provider_data: false,
            update_plan: None,
            update_cancel: None,
            staged_update_cleanup: StagedUpdateCleanup::default(),
            stream_provider: EnvironmentStreamProvider::default(),
            fired_reminders: HashSet::new(),
        }
    }
}

#[derive(Default)]
struct StagedUpdateCleanup {
    staged: Option<std::path::PathBuf>,
    preserve: bool,
}

impl StagedUpdateCleanup {
    fn track(&mut self, staged: std::path::PathBuf) {
        self.cleanup();
        self.staged = Some(staged);
        self.preserve = false;
    }

    fn cleanup(&mut self) {
        if let Some(staged) = self.staged.take() {
            let _ = std::fs::remove_file(staged);
        }
    }

    fn preserve_for_restart(&mut self) {
        self.preserve = true;
        self.staged = None;
    }
}

impl Drop for StagedUpdateCleanup {
    fn drop(&mut self) {
        if !self.preserve {
            self.cleanup();
        }
    }
}

impl App {
    pub async fn run(mut self, terminal: &mut ratatui::DefaultTerminal) -> Result<()> {
        let provider = DataProvider::from_env()?;
        let live_provider = crate::providers::api_football::ApiFootballClient::from_env()?;
        self.stream_provider = EnvironmentStreamProvider::from_env()?;
        crate::providers::viewing::validate_catalog()?;
        let data_source_id = provider
            .as_ref()
            .map(DataProvider::cache_key)
            .unwrap_or_else(|| FOOTBALL_DATA_CACHE_KEY.to_owned());
        let preferences = PreferencesStore::new(&data_source_id)?;
        self.preferences = preferences.load().await?;
        if let Some(date) = self
            .preferences
            .default_date
            .as_deref()
            .and_then(|date| NaiveDate::parse_from_str(date, "%Y-%m-%d").ok())
        {
            self.current_date = date;
        }
        self.competition_filter = self.preferences.default_competition;
        self.team_filter = self.preferences.default_team;
        self.match_filter = match self.preferences.default_status_filter.as_str() {
            "live" => MatchFilter::Live,
            "scheduled" => MatchFilter::Scheduled,
            "finished" => MatchFilter::Finished,
            "other" => MatchFilter::Other,
            _ => MatchFilter::All,
        };
        if let Some(notes) = updates::acknowledge_pending_update() {
            self.preferences.latest_release_notes = notes;
            self.preferences.pending_welcome = true;
            preferences.save(self.preferences.clone()).await?;
        }
        if self.preferences.pending_welcome {
            self.overlay = Some(Overlay::Welcome);
        } else if !self.preferences.setup_dismissed {
            self.overlay = Some(Overlay::FirstRun);
        }
        self.demo_mode = provider.is_none();
        if self.demo_mode {
            self.data_source = "Demo fixtures".to_owned();
        }
        self.live_feed_enabled = live_provider.is_some();
        if self.live_feed_enabled {
            self.live_feed_message = Some(
                "API-Football account coverage is unverified until its league catalog is checked."
                    .to_owned(),
            );
        }
        self.competition_selection_requires_fetch = provider
            .as_ref()
            .is_some_and(DataProvider::competition_selection_requires_fetch);
        if let Some(provider) = provider.as_ref() {
            self.data_source = provider.source_label();
            self.fixtures.clear();
            self.competitions.clear();
            self.competition_catalog_loading = true;
            self.freshness = DataFreshness::Loading;
        }

        let cache = FixtureCache::new()?;
        let (command_sender, command_receiver) = mpsc::channel(8);
        let (update_sender, mut update_receiver) = mpsc::channel(8);
        let (release_check_sender, mut release_check_receiver) = mpsc::channel(2);
        let (install_sender, mut install_receiver) = mpsc::unbounded_channel();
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
        if self.preferences.update_check_on_startup
            && self.preferences.update_mode != UpdateMode::Off
        {
            self.start_update_check(&release_check_sender);
        }
        let initial_date = self.current_date;
        tokio::spawn(service::run(
            provider,
            cache.clone(),
            initial_date,
            command_receiver,
            update_sender.clone(),
        ));
        if let Some(live_provider) = live_provider {
            tokio::spawn(service::run_live(live_provider, cache, update_sender));
        }

        let mut events = EventStream::new();
        let mut ticker = tokio::time::interval(Duration::from_secs(1));
        while !self.should_quit {
            terminal.draw(|frame| self.draw(frame))?;
            tokio::select! {
                event = events.next() => {
                    match event {
                        Some(Ok(event)) => self.handle_event(
                            event,
                            &command_sender,
                            &preferences_sender,
                            &release_check_sender,
                            &install_sender,
                        ),
                        Some(Err(error)) => return Err(error).context("reading terminal event"),
                        None => self.should_quit = true,
                    }
                }
                update = update_receiver.recv() => {
                    if let Some(update) = update {
                        self.handle_update(update, &preferences_sender);
                    }
                }
                result = release_check_receiver.recv() => {
                    if let Some(result) = result {
                        self.handle_release_check(result, &preferences_sender);
                    }
                }
                event = install_receiver.recv() => {
                    if let Some(event) = event {
                        self.handle_install_event(event);
                    }
                }
                _ = ticker.tick() => {
                    self.check_reminders();
                    self.expire_stale_live_feed();
                },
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
        release_checks: &mpsc::Sender<UpdateCheckResult>,
        install_events: &mpsc::UnboundedSender<InstallEvent>,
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
                if self.overlay == Some(Overlay::Welcome) {
                    self.preferences.pending_welcome = false;
                    self.overlay = if self.preferences.setup_dismissed {
                        None
                    } else {
                        Some(Overlay::FirstRun)
                    };
                    self.save_preferences(preferences);
                    return;
                }
                if self.overlay == Some(Overlay::FirstRun) {
                    if key.code == KeyCode::Char('?') {
                        self.overlay = Some(Overlay::Help);
                        return;
                    }
                    if key.code == KeyCode::Char('S') {
                        self.preferences.setup_dismissed = true;
                        self.overlay = Some(Overlay::Settings);
                        self.save_preferences(preferences);
                        return;
                    }
                    self.preferences.setup_dismissed = true;
                    self.overlay = None;
                    self.save_preferences(preferences);
                    return;
                }
                if self.overlay == Some(Overlay::Search) {
                    self.handle_search_key(key.code);
                    return;
                }
                if self.overlay == Some(Overlay::WatchOptions) {
                    self.handle_watch_options_key(key.code, preferences);
                    return;
                }
                if self.overlay == Some(Overlay::Reminder) {
                    self.overlay = None;
                    self.reminder_alert = None;
                    return;
                }
                if self.overlay == Some(Overlay::Competitions) {
                    self.handle_competition_key(key.code, commands, preferences);
                    return;
                }
                if self.overlay == Some(Overlay::Updates) {
                    self.handle_update_settings_key(
                        key.code,
                        preferences,
                        release_checks,
                        install_events,
                    );
                    return;
                }
                if self.overlay == Some(Overlay::Settings) {
                    self.handle_settings_key(key.code, commands, preferences, release_checks);
                    return;
                }

                match key.code {
                    KeyCode::Esc => {
                        self.screen = Screen::Home;
                        if self.live_feed_enabled && !self.live_fixtures.is_empty() {
                            self.live_feed_selected = true;
                            self.selected = 0;
                        }
                    }
                    KeyCode::Char('q') => self.should_quit = true,
                    KeyCode::Char('?') => self.overlay = Some(Overlay::Help),
                    KeyCode::Char('S') => {
                        self.settings_query.clear();
                        self.settings_index = 0;
                        self.overlay = Some(Overlay::Settings);
                    }
                    KeyCode::Char('U') => self.overlay = Some(Overlay::Updates),
                    KeyCode::Char('W') => self.overlay = Some(Overlay::Welcome),
                    KeyCode::Char('u') => self.start_update_check(release_checks),
                    KeyCode::Char('/') => {
                        self.search_input = self.search_query.clone();
                        self.overlay = Some(Overlay::Search);
                    }

                    KeyCode::Char('h') | KeyCode::Char('1') => {
                        self.screen = Screen::Home;
                        self.live_feed_selected =
                            self.live_feed_enabled && !self.live_fixtures.is_empty();
                        self.selected = 0;
                    }
                    KeyCode::Char('f') | KeyCode::Char('2') => {
                        self.screen = Screen::Fixtures;
                        self.live_feed_selected = false;
                        self.selected = 0;
                    }
                    KeyCode::Char('r') => self.refresh(commands),
                    KeyCode::Char('d') if self.demo_mode => self.cycle_demo_state(),
                    KeyCode::Char('c') => self.open_competition_picker(),
                    KeyCode::Char('t') => self.cycle_team(preferences),
                    KeyCode::Char('s') => {
                        self.match_filter = self.match_filter.next();
                        self.preferences.default_status_filter = self.match_filter.key().to_owned();
                        self.selected = 0;
                        self.stream_message = None;
                        self.save_preferences(preferences);
                    }
                    KeyCode::Char('[') => self.change_date(-1, commands, preferences),
                    KeyCode::Char(']') => self.change_date(1, commands, preferences),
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
                    KeyCode::Char('g') if self.screen == Screen::MatchCenter => {
                        self.preferences.commentary_language = self
                            .preferences
                            .commentary_language
                            .and_then(CommentaryLanguage::next)
                            .or_else(|| {
                                self.preferences
                                    .commentary_language
                                    .is_none()
                                    .then_some(CommentaryLanguage::Arabic)
                            });
                        self.preference_message = Some(
                            "Commentary preference updated; available tracks are not confirmed."
                                .to_owned(),
                        );
                        self.save_preferences(preferences);
                    }
                    KeyCode::Char('m') => self.toggle_reminder(preferences),
                    KeyCode::Char('b') if self.screen == Screen::MatchCenter => {
                        self.open_stream_page();
                    }
                    KeyCode::Char('w') if self.screen == Screen::MatchCenter => {
                        self.open_watch_options();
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

    fn handle_update_settings_key(
        &mut self,
        key: KeyCode,
        preferences: &mpsc::Sender<Preferences>,
        release_checks: &mpsc::Sender<UpdateCheckResult>,
        install_events: &mpsc::UnboundedSender<InstallEvent>,
    ) {
        match key {
            KeyCode::Esc => {
                if matches!(
                    self.update_install_state,
                    Some(InstallState::Downloading | InstallState::Verification)
                ) && let Some(cancel) = self.update_cancel.take()
                {
                    let _ = cancel.send(());
                }
                self.discard_staged_update();
                if self.update_install_state == Some(InstallState::RestartRequired) {
                    self.update_install_state = None;
                }
                self.overlay = None;
            }
            KeyCode::Char('c') => {
                self.preferences.update_channel = self.preferences.update_channel.next();
                self.update_check_generation = self.update_check_generation.wrapping_add(1);
                self.update_check_pending = false;
                self.update_available = None;
                self.preferences.update_last_checked = None;
                self.preferences.update_last_error = None;
                self.save_preferences(preferences);
                if self.preferences.update_mode != UpdateMode::Off {
                    self.start_update_check(release_checks);
                }
            }
            KeyCode::Char('m') => {
                self.preferences.update_mode = self.preferences.update_mode.next();
                self.save_preferences(preferences);
            }
            KeyCode::Char('s') => {
                self.preferences.update_check_on_startup =
                    !self.preferences.update_check_on_startup;
                self.save_preferences(preferences);
            }
            KeyCode::Char('u') => self.start_update_check(release_checks),
            KeyCode::Char('x') => {
                if let Some(update) = self.update_available.take() {
                    if let Some(cancel) = self.update_cancel.take() {
                        let _ = cancel.send(());
                    }
                    self.preferences.skipped_update_version = Some(update.version);
                    self.preferences.skipped_update_channel = Some(update.channel);
                    self.update_install_state = None;
                    self.discard_staged_update();
                    self.save_preferences(preferences);
                }
            }
            KeyCode::Enter | KeyCode::Char('i') => self.begin_install(install_events),
            KeyCode::Char('r') | KeyCode::Char('R') => {
                if let Some(plan) = &self.update_plan {
                    match updates::restart_with_update(plan) {
                        Ok(()) => {
                            self.staged_update_cleanup.preserve_for_restart();
                            self.should_quit = true;
                        }
                        Err(error) => {
                            self.update_install_state =
                                Some(InstallState::Failed(format!("{error:#}")));
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn begin_install(&mut self, install_events: &mpsc::UnboundedSender<InstallEvent>) {
        if self.update_install_state == Some(InstallState::Downloading)
            || self.update_install_state == Some(InstallState::Verification)
        {
            return;
        }
        let Some(update) = self.update_available.clone() else {
            return;
        };
        self.discard_staged_update();
        match updates::owned_install_path(&updates::current_target()) {
            Ok(_) => {
                self.update_progress = (0, None);
                self.update_cancel = Some(updates::start_install(
                    update,
                    updates::current_target(),
                    install_events.clone(),
                ));
            }
            Err(error) => {
                self.update_install_state = Some(InstallState::Failed(format!(
                    "This build cannot update itself: {error:#}"
                )));
            }
        }
    }

    fn handle_install_event(&mut self, event: InstallEvent) {
        match event {
            InstallEvent::State(state) => {
                if matches!(state, InstallState::Cancelled | InstallState::Failed(_)) {
                    self.update_cancel = None;
                }
                self.update_install_state = Some(state);
            }
            InstallEvent::Progress { received, total } => {
                self.update_progress = (received, total);
            }
            InstallEvent::Ready(plan) => {
                self.update_cancel = None;
                if self.overlay == Some(Overlay::Updates) {
                    self.discard_staged_update();
                    self.update_plan = Some(plan);
                    if let Some(plan) = &self.update_plan {
                        self.staged_update_cleanup.track(plan.staged.clone());
                    }
                    self.update_install_state = Some(InstallState::RestartRequired);
                } else {
                    let _ = std::fs::remove_file(plan.staged);
                }
            }
        }
    }

    fn discard_staged_update(&mut self) {
        if let Some(plan) = self.update_plan.take() {
            let _ = std::fs::remove_file(plan.staged);
        }
        self.staged_update_cleanup.cleanup();
    }

    fn handle_settings_key(
        &mut self,
        key: KeyCode,
        commands: &mpsc::Sender<DataCommand>,
        preferences: &mpsc::Sender<Preferences>,
        release_checks: &mpsc::Sender<UpdateCheckResult>,
    ) {
        let count = self.settings_matches().len();
        match key {
            KeyCode::Esc => self.overlay = None,
            KeyCode::Up | KeyCode::Char('k') => {
                self.settings_index = self.settings_index.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.settings_index = (self.settings_index + 1).min(count.saturating_sub(1));
            }
            KeyCode::Enter => self.activate_setting(commands, preferences, release_checks),
            KeyCode::Backspace => {
                self.settings_query.pop();
                self.settings_index = 0;
            }
            KeyCode::Char(character) if !character.is_control() => {
                self.settings_query.push(character);
                self.settings_index = 0;
            }
            _ => {}
        }
    }

    fn handle_watch_options_key(&mut self, key: KeyCode, preferences: &mpsc::Sender<Preferences>) {
        if self.watch_region_editing {
            match key {
                KeyCode::Esc => {
                    self.watch_region_editing = false;
                    self.watch_region_input =
                        self.preferences.viewing_region.clone().unwrap_or_default();
                }
                KeyCode::Backspace => {
                    self.watch_region_input.pop();
                    self.watch_message = None;
                }
                KeyCode::Enter => {
                    if self.watch_region_input.is_empty() {
                        self.preferences.viewing_region = None;
                        self.watch_message =
                            Some("Region cleared; event availability remains unverified.".into());
                    } else if self.watch_region_input.len() == 2
                        && self
                            .watch_region_input
                            .bytes()
                            .all(|byte| byte.is_ascii_uppercase())
                    {
                        self.preferences.viewing_region = Some(self.watch_region_input.clone());
                        self.watch_message = Some(format!(
                            "Region set to {}; event and access availability remain unverified.",
                            self.watch_region_input
                        ));
                    } else {
                        self.watch_message =
                            Some("Enter a two-letter ISO country code, such as GB or US.".into());
                        return;
                    }
                    self.watch_region_editing = false;
                    self.save_preferences(preferences);
                }
                KeyCode::Char(character)
                    if character.is_ascii_alphabetic() && self.watch_region_input.len() < 2 =>
                {
                    self.watch_region_input.push(character.to_ascii_uppercase());
                    self.watch_message = None;
                }
                _ => {}
            }
            return;
        }

        match key {
            KeyCode::Esc => self.overlay = None,
            KeyCode::Up | KeyCode::Char('k') => {
                self.watch_provider_index = self.watch_provider_index.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.watch_provider_index = (self.watch_provider_index + 1)
                    .min(crate::providers::viewing::catalog().len().saturating_sub(1));
            }
            KeyCode::Char('r') => {
                self.watch_region_input =
                    self.preferences.viewing_region.clone().unwrap_or_default();
                self.watch_region_editing = true;
                self.watch_message = None;
            }
            KeyCode::Enter => self.open_catalog_page(),
            _ => {}
        }
    }

    fn open_watch_options(&mut self) {
        self.watch_provider_index = 0;
        self.watch_message = None;
        self.overlay = Some(Overlay::WatchOptions);
    }

    fn open_catalog_page(&mut self) {
        let Some(provider) = crate::providers::viewing::catalog().get(self.watch_provider_index)
        else {
            self.watch_message = Some("No official provider page is listed.".into());
            return;
        };
        let availability = self
            .selected_fixture()
            .map(|fixture| {
                crate::providers::viewing::resolve_availability(
                    crate::providers::viewing::availability_records(),
                    provider.id,
                    fixture,
                    self.preferences.viewing_region.as_deref(),
                    chrono::Utc::now(),
                )
            })
            .unwrap_or(crate::providers::viewing::AvailabilityStatus::NoListing);
        let event_listing = match availability {
            crate::providers::viewing::AvailabilityStatus::ConfirmedEvent(listing)
            | crate::providers::viewing::AvailabilityStatus::ProviderPage(listing) => Some(listing),
            _ => None,
        };
        let target = if let Some(listing) = event_listing {
            crate::providers::viewing::validate_listing(listing, provider)
                .and_then(|()| reqwest::Url::parse(&listing.event_page_url).map_err(Into::into))
        } else {
            provider.page_url()
        };
        let url = match target {
            Ok(url) => url,
            Err(error) => {
                self.watch_message = Some(format!("Invalid provider catalog entry: {error:#}"));
                return;
            }
        };
        self.watch_message = match crate::playback::open_official_page(&url) {
            Ok(()) => {
                let destination = if event_listing.is_some() {
                    "verified event page"
                } else {
                    "official provider homepage"
                };
                Some(format!(
                    "Opened {} {destination}. Availability state: {}. Check provider terms before viewing.",
                    provider.display_name,
                    availability.label()
                ))
            }
            Err(error) => Some(format!(
                "Could not open {}: {error:#}",
                provider.display_name
            )),
        };
    }

    pub fn settings_matches(&self) -> Vec<usize> {
        const SETTINGS: [&str; 10] = [
            "Provider setup and status",
            "Update channel and status",
            "Default competition",
            "Default date",
            "Status filter",
            "Team filter",
            "Timezone",
            "Display density",
            "Reset filters",
            "First-run checklist",
        ];
        let query = self.settings_query.to_lowercase();
        SETTINGS
            .iter()
            .enumerate()
            .filter_map(|(index, setting)| setting.to_lowercase().contains(&query).then_some(index))
            .collect()
    }

    fn activate_setting(
        &mut self,
        commands: &mpsc::Sender<DataCommand>,
        preferences: &mpsc::Sender<Preferences>,
        release_checks: &mpsc::Sender<UpdateCheckResult>,
    ) {
        let Some(setting) = self.settings_matches().get(self.settings_index).copied() else {
            return;
        };
        match setting {
            0 => {
                self.preference_message = Some(
                    "Provider keys stay in the environment. Use --diagnose only when requested."
                        .to_owned(),
                );
            }
            1 => {
                self.overlay = Some(Overlay::Updates);
                if self.update_available.is_none() && !self.update_check_pending {
                    self.start_update_check(release_checks);
                }
            }
            2 => self.open_competition_picker(),
            3 => {
                let today = today_utc();
                let offset = today.signed_duration_since(self.current_date).num_days();
                if offset == 0 {
                    self.preferences.default_date = Some(today.to_string());
                    self.save_preferences(preferences);
                } else {
                    self.change_date(offset, commands, preferences);
                }
            }
            4 => {
                self.match_filter = self.match_filter.next();
                self.preferences.default_status_filter = self.match_filter.key().to_owned();
                self.selected = 0;
                self.save_preferences(preferences);
            }
            5 => self.cycle_team(preferences),
            6 => {
                self.preferences.timezone = match self.preferences.timezone {
                    DisplayTimezone::Local => DisplayTimezone::Utc,
                    DisplayTimezone::Utc => DisplayTimezone::Local,
                };
                self.save_preferences(preferences);
            }
            7 => {
                self.preferences.compact_display = !self.preferences.compact_display;
                self.save_preferences(preferences);
            }
            8 => self.reset_filters(commands, preferences),
            9 => {
                self.preferences.setup_dismissed = true;
                self.save_preferences(preferences);
            }
            _ => {}
        }
    }

    fn reset_filters(
        &mut self,
        commands: &mpsc::Sender<DataCommand>,
        preferences: &mpsc::Sender<Preferences>,
    ) {
        self.competition_filter = None;
        self.team_filter = None;
        self.match_filter = MatchFilter::All;
        self.preferences.default_competition = None;
        self.preferences.default_team = None;
        self.preferences.default_status_filter = "all".to_owned();
        self.preferences.live_only = false;
        self.preferences.followed_only = false;
        self.search_query.clear();
        self.search_input.clear();
        self.selected = 0;
        self.fixtures.clear();
        self.last_updated = None;
        self.has_provider_data = false;
        self.freshness = DataFreshness::Loading;
        self.provider_message = None;
        self.stream_message = None;
        if self.competition_selection_requires_fetch {
            self.send_command(commands, DataCommand::SelectCompetition(None));
        }
        self.send_command(commands, DataCommand::SelectDate(self.current_date));
        self.save_preferences(preferences);
    }

    fn start_update_check(&mut self, release_checks: &mpsc::Sender<UpdateCheckResult>) {
        if self.update_check_pending {
            return;
        }
        self.update_check_generation = self.update_check_generation.wrapping_add(1);
        self.update_check_pending = true;
        self.preferences.update_last_error = None;
        updates::start_check(
            self.update_check_generation,
            self.preferences.update_channel,
            updates::current_version().to_owned(),
            updates::current_commit().map(str::to_owned),
            updates::current_build_date().map(str::to_owned),
            updates::current_target(),
            release_checks.clone(),
        );
    }

    fn handle_release_check(
        &mut self,
        result: UpdateCheckResult,
        preferences: &mpsc::Sender<Preferences>,
    ) {
        if result.generation != self.update_check_generation
            || result.channel != self.preferences.update_channel
        {
            return;
        }
        self.update_check_pending = false;
        self.preferences.update_last_checked = Some(result.checked_at.to_rfc3339());
        match result.result {
            Ok(available) => {
                self.preferences.update_last_error = None;
                self.update_available = available.filter(|available| {
                    self.preferences.skipped_update_version.as_deref()
                        != Some(available.version.as_str())
                        || self.preferences.skipped_update_channel != Some(available.channel)
                });
            }
            Err(message) => {
                self.preferences.update_last_error = Some(message);
                self.update_available = None;
            }
        }
        self.save_preferences(preferences);
    }

    fn handle_update(&mut self, update: DataUpdate, preferences: &mpsc::Sender<Preferences>) {
        match update {
            DataUpdate::LiveSnapshot {
                fixtures,
                fetched_at,
                from_cache,
                warning,
            } => {
                self.live_fixtures = fixtures;
                self.live_updated_at = Some(fetched_at);
                self.live_feed_stale = from_cache;
                if self.screen == Screen::Home && !self.live_fixtures.is_empty() {
                    self.live_feed_selected = true;
                    self.selected = self.selected.min(self.live_fixtures.len() - 1);
                } else if self.live_fixtures.is_empty() {
                    self.live_feed_selected = false;
                    self.selected = 0;
                }
                if from_cache {
                    for fixture in &mut self.live_fixtures {
                        fixture.status = MatchStatus::Delayed("STALE".to_owned());
                    }
                }
                self.live_feed_message = Some(format!(
                    "API-Football · {} {} · checked {} UTC · account coverage unverified{}",
                    self.live_fixtures.len(),
                    if from_cache {
                        "cached"
                    } else {
                        "confirmed live"
                    },
                    fetched_at.format("%H:%M"),
                    warning
                        .as_deref()
                        .map(|message| format!(" · {message}"))
                        .unwrap_or_default()
                ));
            }
            DataUpdate::LiveFailed(message) => {
                if !self.live_fixtures.is_empty() {
                    self.live_feed_stale = true;
                    for fixture in &mut self.live_fixtures {
                        fixture.status = MatchStatus::Delayed("STALE".to_owned());
                    }
                }
                self.live_feed_message = Some(match self.live_updated_at {
                    Some(updated_at) => format!(
                        "API-Football refresh failed; last successful update {} UTC · {message}",
                        updated_at.format("%H:%M")
                    ),
                    None => format!("API-Football live feed unavailable · {message}"),
                });
            }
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
                self.retain_valid_filters(preferences);
            }
            DataUpdate::Competitions(competitions) => {
                self.competitions = competitions;
                self.competition_catalog_loading = false;
                self.competition_catalog_error = None;
                self.retain_valid_filters(preferences);
            }
            DataUpdate::CompetitionsFailed(message) => {
                self.competition_catalog_loading = false;
                self.competition_catalog_error = Some(message.clone());
                self.provider_message = Some(message);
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
                self.competitions = self
                    .fixtures
                    .iter()
                    .map(|fixture| fixture.competition.clone())
                    .fold(Vec::new(), |mut competitions, competition| {
                        if !competitions
                            .iter()
                            .any(|entry: &crate::domain::Competition| entry.id == competition.id)
                        {
                            competitions.push(competition);
                        }
                        competitions
                    });
                self.competition_catalog_loading = false;
                self.competition_catalog_error = None;
                self.freshness = DataFreshness::Demo;
                self.provider_message = None;
                self.demo_mode = true;
                self.has_provider_data = false;
                self.selected = 0;
                self.retain_valid_filters(preferences);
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
        if self.live_feed_selected {
            self.preference_message =
                Some("Following is available for schedule-provider fixtures only.".to_owned());
            return;
        }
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
        if self.live_feed_selected {
            self.preference_message =
                Some("Following is available for schedule-provider fixtures only.".to_owned());
            return;
        }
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
        if self.live_feed_selected {
            self.preference_message =
                Some("Reminders are available for schedule-provider fixtures only.".to_owned());
            return;
        }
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

    fn change_date(
        &mut self,
        days: i64,
        commands: &mpsc::Sender<DataCommand>,
        preferences: &mpsc::Sender<Preferences>,
    ) {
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
        self.preferences.default_date = Some(next_date.to_string());
        self.selected = 0;
        self.fixtures.clear();
        self.last_updated = None;
        self.has_provider_data = false;
        self.team_filter = None;
        self.preferences.default_team = None;
        self.freshness = DataFreshness::Loading;
        self.provider_message = None;
        self.stream_message = None;
        self.send_command(commands, DataCommand::SelectDate(next_date));
        self.save_preferences(preferences);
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

    fn open_competition_picker(&mut self) {
        self.stream_message = None;
        self.competition_picker_index = self
            .competition_filter
            .and_then(|id| {
                self.competitions
                    .iter()
                    .position(|competition| competition.id == id)
                    .map(|index| index + 1)
            })
            .unwrap_or_default();
        self.overlay = Some(Overlay::Competitions);
    }

    fn handle_competition_key(
        &mut self,
        key: KeyCode,
        commands: &mpsc::Sender<DataCommand>,
        preferences: &mpsc::Sender<Preferences>,
    ) {
        let option_count = self.competitions.len() + 1;
        match key {
            KeyCode::Esc => self.overlay = None,
            KeyCode::Up | KeyCode::Char('k') => {
                self.competition_picker_index = self.competition_picker_index.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.competition_picker_index =
                    (self.competition_picker_index + 1).min(option_count.saturating_sub(1));
            }
            KeyCode::Enter => {
                let competition_id = self
                    .competition_picker_index
                    .checked_sub(1)
                    .and_then(|index| self.competitions.get(index))
                    .map(|competition| competition.id);
                self.competition_filter = competition_id;
                self.preferences.default_competition = competition_id;
                self.team_filter = None;
                self.preferences.default_team = None;
                self.selected = 0;
                self.overlay = None;
                self.save_preferences(preferences);
                if self.competition_selection_requires_fetch {
                    self.freshness = DataFreshness::Loading;
                    self.provider_message = None;
                    self.send_command(commands, DataCommand::SelectCompetition(competition_id));
                }
            }
            _ => {}
        }
    }

    fn cycle_team(&mut self, preferences: &mpsc::Sender<Preferences>) {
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
        self.preferences.default_team = self.team_filter;
        self.selected = 0;
        self.save_preferences(preferences);
    }

    fn retain_valid_filters(&mut self, preferences: &mpsc::Sender<Preferences>) {
        let mut changed = false;
        let competitions: Vec<u32> = self
            .competitions
            .iter()
            .map(|competition| competition.id)
            .collect();
        if !competitions.is_empty()
            && self
                .competition_filter
                .is_some_and(|id| !competitions.contains(&id))
        {
            self.competition_filter = None;
            self.preferences.default_competition = None;
            changed = true;
        }
        if self.has_provider_data || self.freshness == DataFreshness::Demo {
            let teams: Vec<u32> = self
                .fixtures
                .iter()
                .flat_map(|fixture| [fixture.home.id, fixture.away.id])
                .collect();
            if self.team_filter.is_some_and(|id| !teams.contains(&id)) {
                self.team_filter = None;
                self.preferences.default_team = None;
                changed = true;
            }
        }
        if changed {
            self.selected = 0;
            self.save_preferences(preferences);
        }
    }

    fn expire_stale_live_feed(&mut self) {
        let stale_ttl =
            chrono::Duration::from_std(crate::providers::api_football::STALE_SNAPSHOT_TTL)
                .unwrap_or_else(|_| chrono::Duration::minutes(30));
        if self.live_feed_stale
            && self
                .live_updated_at
                .is_some_and(|updated_at| Utc::now().signed_duration_since(updated_at) >= stale_ttl)
        {
            self.live_fixtures.clear();
            self.live_updated_at = None;
            self.live_feed_selected = false;
            self.selected = 0;
            self.live_feed_message =
                Some("Saved live snapshot expired; waiting for fresh provider data.".to_owned());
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
                    && self.match_filter.matches(fixture)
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
        !self.is_live_feed_fixture(fixture) && self.preferences.reminders.contains(&fixture.id)
    }

    fn move_selection(&mut self, direction: isize) {
        if self.live_feed_selected && !self.live_fixtures.is_empty() {
            let last = self.live_fixtures.len() - 1;
            self.selected = if direction < 0 {
                self.selected.saturating_sub(1)
            } else {
                (self.selected + 1).min(last)
            };
            self.stream_message = None;
            return;
        }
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
        if self.live_feed_selected {
            self.live_fixtures.get(self.selected)
        } else {
            self.visible_fixtures().get(self.selected).copied()
        }
    }

    pub fn is_demo_mode(&self) -> bool {
        self.demo_mode
    }

    pub fn stream_resolution(&self, fixture: &Fixture) -> StreamResolution<'_> {
        if self.is_live_feed_fixture(fixture) {
            StreamResolution::Unavailable
        } else {
            self.stream_provider.resolve(fixture)
        }
    }

    fn is_live_feed_fixture(&self, fixture: &Fixture) -> bool {
        self.live_fixtures
            .iter()
            .any(|live_fixture| std::ptr::eq(live_fixture, fixture))
    }

    fn open_stream_page(&mut self) {
        if self.live_feed_selected {
            self.stream_message =
                Some("No provider-page mapping is available for this live-feed match.".to_owned());
            return;
        }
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
            Ok(()) => Some(
                "Opened provider page; choose commentary in its player if available.".to_owned(),
            ),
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
    use ratatui::{Terminal, backend::TestBackend};

    fn preference_sender() -> mpsc::Sender<Preferences> {
        let (sender, _) = mpsc::channel(8);
        sender
    }

    #[test]
    fn live_feed_success_is_independent_and_stale_results_are_not_live() {
        let mut app = App {
            live_feed_enabled: true,
            ..App::default()
        };
        let preferences = preference_sender();
        let mut fixture = mock::fixtures()[0].clone();
        app.handle_update(
            DataUpdate::LiveSnapshot {
                fixtures: vec![fixture.clone()],
                fetched_at: Utc::now(),
                from_cache: false,
                warning: None,
            },
            &preferences,
        );
        assert_eq!(app.live_fixtures.len(), 1);
        assert!(!app.live_feed_stale);
        assert!(app.live_feed_selected);
        assert!(app.live_fixtures[0].is_live());

        app.handle_update(
            DataUpdate::LiveFailed("temporary provider outage".to_owned()),
            &preferences,
        );
        assert!(app.live_feed_stale);
        assert!(!app.live_fixtures[0].is_live());
        assert!(matches!(
            app.live_fixtures[0].status,
            MatchStatus::Delayed(ref state) if state == "STALE"
        ));

        fixture.status = MatchStatus::HalfTime;
        app.handle_update(
            DataUpdate::LiveSnapshot {
                fixtures: vec![fixture],
                fetched_at: Utc::now(),
                from_cache: false,
                warning: None,
            },
            &preferences,
        );
        assert!(!app.live_feed_stale);
        assert!(app.live_fixtures[0].is_live());
    }

    #[test]
    fn global_live_match_can_be_selected_without_using_schedule_provider_ids() {
        let mut schedule_fixture = mock::fixtures()[0].clone();
        schedule_fixture.id = 987;
        let mut live_fixture = schedule_fixture.clone();
        live_fixture.home.name = "Global-feed home".to_owned();
        let mut app = App {
            fixtures: vec![schedule_fixture],
            live_fixtures: vec![live_fixture],
            live_feed_enabled: true,
            live_feed_selected: true,
            preferences: Preferences {
                reminders: vec![987],
                ..Preferences::default()
            },
            ..App::default()
        };

        assert_eq!(
            app.selected_fixture()
                .map(|fixture| fixture.home.name.as_str()),
            Some("Global-feed home")
        );
        assert!(!app.has_reminder(app.selected_fixture().expect("selected live fixture")));
        assert!(
            app.stream_resolution(app.selected_fixture().expect("selected live fixture"))
                .page()
                .is_none()
        );
        app.open_stream_page();
        assert!(
            app.stream_message
                .as_deref()
                .is_some_and(|message| message.contains("No provider-page mapping"))
        );

        let (preferences, _receiver) = mpsc::channel(1);
        app.toggle_reminder(&preferences);
        assert_eq!(app.preferences.reminders, vec![987]);
    }

    #[test]
    fn global_live_match_center_works_when_schedule_provider_has_no_fixtures() {
        let mut app = App::default();
        let fixture = mock::fixtures()[0].clone();
        app.fixtures.clear();
        app.freshness = DataFreshness::Empty;
        app.live_feed_enabled = true;
        app.live_fixtures = vec![fixture.clone()];
        app.live_feed_selected = true;
        app.screen = Screen::MatchCenter;

        let mut terminal = Terminal::new(TestBackend::new(120, 40)).expect("test terminal");
        terminal
            .draw(|frame| app.draw(frame))
            .expect("render live match center");
        let text: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect();

        assert!(text.contains(&fixture.home.name));
        assert!(text.contains("MATCH STATISTICS"));
    }

    #[test]
    fn cached_live_snapshot_is_stale_and_expires() {
        let fetched_at = Utc::now()
            - chrono::Duration::from_std(crate::providers::api_football::STALE_SNAPSHOT_TTL)
                .expect("valid TTL")
            - chrono::Duration::seconds(1);
        let mut app = App {
            live_feed_enabled: true,
            ..App::default()
        };
        let preferences = preference_sender();
        let mut fixture = mock::fixtures()[0].clone();
        fixture.status = MatchStatus::Live { minute: Some(20) };
        app.handle_update(
            DataUpdate::LiveSnapshot {
                fixtures: vec![fixture],
                fetched_at,
                from_cache: true,
                warning: None,
            },
            &preferences,
        );
        assert!(app.live_feed_stale);
        app.expire_stale_live_feed();
        assert!(app.live_fixtures.is_empty());
        assert!(app.live_updated_at.is_none());
    }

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
    fn competition_picker_selects_provider_catalog_entry() {
        let mut app = App {
            competition_selection_requires_fetch: true,
            ..App::default()
        };
        let expected = app.competitions[1].id;
        app.open_competition_picker();
        app.competition_picker_index = 2;
        let (commands, mut receiver) = mpsc::channel(1);
        let (preferences, mut saved) = mpsc::channel(1);
        app.handle_competition_key(KeyCode::Enter, &commands, &preferences);
        assert_eq!(
            saved
                .try_recv()
                .expect("persist competition default")
                .default_competition,
            Some(expected)
        );

        assert_eq!(app.competition_filter, Some(expected));
        assert!(
            app.visible_fixtures()
                .iter()
                .all(|fixture| fixture.competition.id == expected)
        );
        assert!(matches!(
            receiver.try_recv().expect("competition command"),
            DataCommand::SelectCompetition(Some(id)) if id == expected
        ));
    }

    #[test]
    fn team_filter_and_match_status_filter_compose() {
        let mut app = App {
            match_filter: MatchFilter::Live,
            ..App::default()
        };
        assert!(!app.visible_fixtures().is_empty());
        assert!(
            app.visible_fixtures()
                .iter()
                .all(|fixture| fixture.is_live())
        );

        app.match_filter = MatchFilter::Finished;
        assert!(!app.visible_fixtures().is_empty());
        assert!(
            app.visible_fixtures()
                .iter()
                .all(|fixture| matches!(fixture.status, MatchStatus::FullTime))
        );
        let (preferences, _) = mpsc::channel(1);
        app.cycle_team(&preferences);
        assert!(app.team_filter.is_some());
        assert!(app.visible_fixtures().iter().all(|fixture| {
            Some(fixture.home.id) == app.team_filter || Some(fixture.away.id) == app.team_filter
        }));
    }

    #[test]
    fn selected_date_and_status_filter_are_saved_as_defaults() {
        let mut app = App::default();
        let (commands, _) = mpsc::channel(2);
        let (preferences, mut saved) = mpsc::channel(4);
        let (release_checks, _) = mpsc::channel(1);
        let (install_events, _) = mpsc::unbounded_channel();

        app.change_date(1, &commands, &preferences);
        assert_eq!(
            app.preferences.default_date.as_deref(),
            Some(app.current_date.to_string().as_str())
        );
        assert_eq!(
            saved
                .try_recv()
                .expect("date preference saved")
                .default_date,
            app.preferences.default_date
        );
        app.handle_event(
            Event::Key(crossterm::event::KeyEvent::new(
                KeyCode::Char('s'),
                KeyModifiers::NONE,
            )),
            &commands,
            &preferences,
            &release_checks,
            &install_events,
        );
        assert_eq!(app.preferences.default_status_filter, "live");
        assert_eq!(
            saved
                .try_recv()
                .expect("status preference saved")
                .default_status_filter,
            "live"
        );
    }

    #[test]
    fn reset_filters_clears_only_browsing_defaults() {
        let mut app = App {
            competition_filter: Some(2021),
            team_filter: Some(64),
            match_filter: MatchFilter::Finished,
            current_date: NaiveDate::from_ymd_opt(2026, 12, 12).expect("date"),
            search_query: "Liverpool".to_owned(),
            preferences: Preferences {
                followed_teams: vec![64],
                reminders: vec![42],
                followed_only: true,
                live_only: true,
                default_date: Some("2026-12-12".to_owned()),
                ..Preferences::default()
            },
            ..App::default()
        };
        let (commands, mut command_receiver) = mpsc::channel(2);
        let (preferences, mut saved) = mpsc::channel(2);
        app.reset_filters(&commands, &preferences);

        assert_eq!(app.competition_filter, None);
        assert_eq!(app.team_filter, None);
        assert_eq!(app.match_filter, MatchFilter::All);
        assert_eq!(
            app.current_date,
            NaiveDate::from_ymd_opt(2026, 12, 12).expect("date")
        );
        assert_eq!(app.preferences.default_date.as_deref(), Some("2026-12-12"));
        assert!(matches!(
            command_receiver.try_recv().expect("refresh preserved date"),
            DataCommand::SelectDate(date) if date == app.current_date
        ));
        assert!(app.search_query.is_empty());
        assert!(app.preferences.followed_teams.contains(&64));
        assert!(app.preferences.reminders.contains(&42));
        let persisted = saved.try_recv().expect("reset preferences saved");
        assert_eq!(persisted.default_status_filter, "all");
        assert!(persisted.default_competition.is_none());
        assert_eq!(persisted.default_date.as_deref(), Some("2026-12-12"));
        assert!(!persisted.live_only && !persisted.followed_only);
    }

    #[test]
    fn restored_filters_wait_for_data_then_persist_invalid_filter_cleanup() {
        let mut app = App {
            competition_filter: Some(9999),
            team_filter: Some(64),
            competitions: Vec::new(),
            fixtures: Vec::new(),
            has_provider_data: false,
            freshness: DataFreshness::Loading,
            preferences: Preferences {
                default_competition: Some(9999),
                default_team: Some(64),
                ..Preferences::default()
            },
            ..App::default()
        };
        let (preferences, mut saved) = mpsc::channel(4);
        app.retain_valid_filters(&preferences);
        assert_eq!(app.competition_filter, Some(9999));
        assert_eq!(app.team_filter, Some(64));
        assert!(saved.try_recv().is_err());

        app.competitions = vec![mock::fixtures()[0].competition.clone()];
        app.retain_valid_filters(&preferences);
        assert_eq!(app.competition_filter, None);
        assert_eq!(app.team_filter, Some(64));
        let saved_preferences = saved.try_recv().expect("invalid competition persisted");
        assert!(saved_preferences.default_competition.is_none());
        assert_eq!(saved_preferences.default_team, Some(64));

        app.fixtures = vec![mock::fixtures()[0].clone()];
        app.has_provider_data = true;
        app.retain_valid_filters(&preferences);
        assert_eq!(app.team_filter, Some(64));
        assert_eq!(app.preferences.default_team, Some(64));
        assert!(saved.try_recv().is_err());

        app.team_filter = Some(9998);
        app.preferences.default_team = Some(9998);
        app.retain_valid_filters(&preferences);
        assert_eq!(app.team_filter, None);
        assert_eq!(app.preferences.default_team, None);
        assert!(
            saved
                .try_recv()
                .expect("invalid team cleanup persisted")
                .default_team
                .is_none()
        );
    }

    #[test]
    fn update_for_another_date_does_not_replace_current_matches() {
        let mut app = App::default();
        let fixture_count = app.fixtures.len();
        let other_date = app.current_date.succ_opt().expect("next date");
        let preferences = preference_sender();
        app.handle_update(
            DataUpdate::Failed {
                date: other_date,
                message: "not current".to_owned(),
            },
            &preferences,
        );
        assert_eq!(app.fixtures.len(), fixture_count);
        assert_eq!(app.freshness, DataFreshness::Demo);
    }

    #[test]
    fn failed_refresh_keeps_provider_snapshot_marked_as_cached() {
        let mut app = App::default();
        let date = app.current_date;
        let preferences = preference_sender();
        app.handle_update(
            DataUpdate::Snapshot {
                date,
                snapshot: crate::storage::CachedSnapshot {
                    fetched_at: chrono::Utc::now(),
                    fixtures: mock::fixtures_on(date),
                },
                from_cache: true,
                warning: None,
            },
            &preferences,
        );
        let fixture_count = app.fixtures.len();

        app.handle_update(
            DataUpdate::Failed {
                date,
                message: "provider unavailable".to_owned(),
            },
            &preferences,
        );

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
        let (release_checks, _) = mpsc::channel(1);
        let (install_events, _) = mpsc::unbounded_channel();

        app.handle_event(
            Event::Key(crossterm::event::KeyEvent::new(
                KeyCode::Char('b'),
                KeyModifiers::NONE,
            )),
            &commands,
            &preferences,
            &release_checks,
            &install_events,
        );

        assert!(
            app.stream_message
                .as_deref()
                .is_some_and(|message| message.starts_with("No viewing provider configured"))
        );
    }

    #[test]
    fn watch_options_accept_and_persist_an_explicit_region_code() {
        let mut app = App {
            screen: Screen::MatchCenter,
            ..App::default()
        };
        let (commands, _) = mpsc::channel(1);
        let (preferences, mut saved_preferences) = mpsc::channel(1);
        let (release_checks, _) = mpsc::channel(1);
        let (install_events, _) = mpsc::unbounded_channel();

        app.handle_event(
            Event::Key(crossterm::event::KeyEvent::new(
                KeyCode::Char('w'),
                KeyModifiers::NONE,
            )),
            &commands,
            &preferences,
            &release_checks,
            &install_events,
        );
        assert_eq!(app.overlay, Some(Overlay::WatchOptions));

        app.handle_watch_options_key(KeyCode::Char('r'), &preferences);
        app.handle_watch_options_key(KeyCode::Char('g'), &preferences);
        app.handle_watch_options_key(KeyCode::Char('b'), &preferences);
        app.handle_watch_options_key(KeyCode::Enter, &preferences);

        assert_eq!(app.preferences.viewing_region.as_deref(), Some("GB"));
        assert!(
            app.watch_message
                .as_deref()
                .is_some_and(|message| message.contains("remain unverified"))
        );
        assert_eq!(
            saved_preferences
                .try_recv()
                .expect("region change is queued for persistence")
                .viewing_region
                .as_deref(),
            Some("GB")
        );
    }

    #[test]
    fn watch_options_reject_invalid_region_and_keep_region_unset() {
        let mut app = App {
            overlay: Some(Overlay::WatchOptions),
            watch_region_editing: true,
            ..App::default()
        };
        let (preferences, mut saved_preferences) = mpsc::channel(1);

        app.handle_watch_options_key(KeyCode::Char('1'), &preferences);
        app.handle_watch_options_key(KeyCode::Char('b'), &preferences);
        app.handle_watch_options_key(KeyCode::Enter, &preferences);

        assert_eq!(app.preferences.viewing_region, None);
        assert!(saved_preferences.try_recv().is_err());
        assert!(
            app.watch_message
                .as_deref()
                .is_some_and(|message| message.contains("two-letter ISO country code"))
        );
        assert!(app.watch_region_editing);
    }

    #[test]
    fn commentary_preference_cycles_without_claiming_track_availability() {
        let mut app = App {
            screen: Screen::MatchCenter,
            ..App::default()
        };
        let (commands, _) = mpsc::channel(1);
        let (preferences, mut saved_preferences) = mpsc::channel(1);
        let (release_checks, _) = mpsc::channel(1);
        let (install_events, _) = mpsc::unbounded_channel();

        for expected in [
            Some(CommentaryLanguage::Arabic),
            Some(CommentaryLanguage::English),
            Some(CommentaryLanguage::Spanish),
            None,
        ] {
            app.handle_event(
                Event::Key(crossterm::event::KeyEvent::new(
                    KeyCode::Char('g'),
                    KeyModifiers::NONE,
                )),
                &commands,
                &preferences,
                &release_checks,
                &install_events,
            );
            assert_eq!(app.preferences.commentary_language, expected);
            assert!(
                app.preference_message
                    .as_deref()
                    .is_some_and(|message| message.contains("not confirmed"))
            );
            assert_eq!(
                saved_preferences
                    .try_recv()
                    .expect("preference is queued for persistence")
                    .commentary_language,
                expected
            );
        }
    }

    #[test]
    fn browser_shortcut_is_contextual_to_match_center() {
        let mut app = App::default();
        let (commands, _) = mpsc::channel(1);
        let (preferences, _) = mpsc::channel(1);
        let (release_checks, _) = mpsc::channel(1);
        let (install_events, _) = mpsc::unbounded_channel();

        app.handle_event(
            Event::Key(crossterm::event::KeyEvent::new(
                KeyCode::Char('b'),
                KeyModifiers::NONE,
            )),
            &commands,
            &preferences,
            &release_checks,
            &install_events,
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
    fn update_discovery_results_refresh_and_persist_status() {
        let mut app = App::default();
        let (preferences, mut saved_preferences) = mpsc::channel(1);
        let checked_at = Utc::now();
        app.update_check_pending = true;
        app.handle_release_check(
            UpdateCheckResult {
                generation: 0,
                channel: crate::storage::UpdateChannel::Stable,
                checked_at,
                result: Ok(Some(AvailableUpdate {
                    version: "0.2.0".to_owned(),
                    channel: crate::storage::UpdateChannel::Stable,
                    commit: None,
                    notes: Some("Short change note".to_owned()),
                })),
            },
            &preferences,
        );

        assert!(!app.update_check_pending);
        assert_eq!(
            app.update_available
                .as_ref()
                .map(|available| available.version.as_str()),
            Some("0.2.0")
        );
        assert!(app.update_install_state.is_none());
        assert_eq!(
            app.preferences.update_last_checked.as_deref(),
            Some(checked_at.to_rfc3339().as_str())
        );
        assert!(
            saved_preferences
                .try_recv()
                .expect("update status is persisted")
                .update_last_checked
                .is_some()
        );
    }

    #[test]
    fn skipping_an_offered_version_persists_without_disabling_checks() {
        let mut app = App {
            overlay: Some(Overlay::Updates),
            update_available: Some(AvailableUpdate {
                version: "0.2.0".to_owned(),
                channel: crate::storage::UpdateChannel::Stable,
                commit: None,
                notes: None,
            }),
            ..App::default()
        };
        let (preferences, mut saved_preferences) = mpsc::channel(4);
        let (release_checks, _) = mpsc::channel(1);
        let (install_events, _) = mpsc::unbounded_channel();

        app.handle_update_settings_key(
            KeyCode::Char('x'),
            &preferences,
            &release_checks,
            &install_events,
        );

        assert!(app.update_available.is_none());
        assert_eq!(
            app.preferences.skipped_update_version.as_deref(),
            Some("0.2.0")
        );
        assert_eq!(
            app.preferences.skipped_update_channel,
            Some(crate::storage::UpdateChannel::Stable)
        );
        assert_eq!(app.preferences.update_mode, UpdateMode::Notify);
        assert!(app.preferences.update_check_on_startup);
        let saved = saved_preferences
            .try_recv()
            .expect("skip choice is persisted");
        assert_eq!(saved.skipped_update_version.as_deref(), Some("0.2.0"));

        app.update_check_pending = true;
        app.handle_release_check(
            UpdateCheckResult {
                generation: 0,
                channel: crate::storage::UpdateChannel::Stable,
                checked_at: Utc::now(),
                result: Ok(Some(AvailableUpdate {
                    version: "0.2.0".to_owned(),
                    channel: crate::storage::UpdateChannel::Stable,
                    commit: None,
                    notes: None,
                })),
            },
            &preferences,
        );
        assert!(app.update_available.is_none());

        app.update_check_pending = true;
        app.handle_release_check(
            UpdateCheckResult {
                generation: 0,
                channel: crate::storage::UpdateChannel::Stable,
                checked_at: Utc::now(),
                result: Ok(Some(AvailableUpdate {
                    version: "0.2.1".to_owned(),
                    channel: crate::storage::UpdateChannel::Stable,
                    commit: None,
                    notes: None,
                })),
            },
            &preferences,
        );
        assert_eq!(
            app.update_available
                .as_ref()
                .map(|available| available.version.as_str()),
            Some("0.2.1")
        );
    }

    #[test]
    fn release_check_for_previous_channel_cannot_replace_current_status() {
        let mut app = App::default();
        app.preferences.update_mode = UpdateMode::Off;
        app.update_check_pending = true;
        let (preferences, _) = mpsc::channel(2);
        let (release_checks, _) = mpsc::channel(1);
        let (install_events, _) = mpsc::unbounded_channel();
        app.handle_update_settings_key(
            KeyCode::Char('c'),
            &preferences,
            &release_checks,
            &install_events,
        );
        assert_eq!(
            app.preferences.update_channel,
            crate::storage::UpdateChannel::Rolling
        );
        app.update_check_pending = true;

        app.handle_release_check(
            UpdateCheckResult {
                generation: 0,
                channel: crate::storage::UpdateChannel::Stable,
                checked_at: Utc::now(),
                result: Ok(Some(AvailableUpdate {
                    version: "9.9.9".to_owned(),
                    channel: crate::storage::UpdateChannel::Stable,
                    commit: None,
                    notes: None,
                })),
            },
            &preferences,
        );

        assert!(app.update_available.is_none());
        assert!(app.preferences.update_last_checked.is_none());
        assert!(app.update_check_pending);
    }

    #[test]
    fn update_settings_can_turn_off_startup_checks_and_select_rolling() {
        let mut app = App::default();
        assert_eq!(
            app.preferences.update_channel,
            crate::storage::UpdateChannel::Stable
        );
        let (preferences, mut saved_preferences) = mpsc::channel(2);
        let (release_checks, _) = mpsc::channel(1);
        let (install_events, _) = mpsc::unbounded_channel();
        app.preferences.update_mode = UpdateMode::Off;

        app.handle_update_settings_key(
            KeyCode::Char('c'),
            &preferences,
            &release_checks,
            &install_events,
        );
        app.handle_update_settings_key(
            KeyCode::Char('s'),
            &preferences,
            &release_checks,
            &install_events,
        );

        assert_eq!(
            app.preferences.update_channel,
            crate::storage::UpdateChannel::Rolling
        );
        assert!(!app.preferences.update_check_on_startup);
        assert_eq!(
            saved_preferences
                .try_recv()
                .expect("channel preference saved")
                .update_channel,
            crate::storage::UpdateChannel::Rolling
        );
        assert!(
            !saved_preferences
                .try_recv()
                .expect("startup preference saved")
                .update_check_on_startup
        );
    }

    #[test]
    fn source_build_cannot_self_install_discovered_release() {
        let mut app = App {
            update_available: Some(AvailableUpdate {
                version: "0.2.0".to_owned(),
                channel: crate::storage::UpdateChannel::Stable,
                commit: None,
                notes: None,
            }),
            ..App::default()
        };
        let (events, _) = mpsc::unbounded_channel();
        app.begin_install(&events);
        assert!(matches!(
            app.update_install_state,
            Some(InstallState::Failed(ref message)) if message.contains("cannot update itself")
        ));
        assert!(app.update_cancel.is_none());
    }

    fn staged_update_plan(path: std::path::PathBuf) -> updates::InstallPlan {
        updates::InstallPlan {
            executable: path.with_file_name("sportui"),
            staged: path,
            version: "0.2.0".to_owned(),
            commit: None,
            notes: None,
        }
    }

    fn local_stage_directory() -> tempfile::TempDir {
        tempfile::Builder::new()
            .prefix(".sportui-stage-test-")
            .tempdir_in(".")
            .expect("create project-local test stage directory")
    }

    #[test]
    fn staged_updates_are_removed_when_deferred_retried_or_replaced() {
        let directory = local_stage_directory();
        let deferred_path = directory.path().join("deferred-stage");
        std::fs::write(&deferred_path, b"staged").expect("write deferred stage");
        let mut deferred = App {
            overlay: Some(Overlay::Updates),
            update_install_state: Some(InstallState::RestartRequired),
            update_plan: Some(staged_update_plan(deferred_path.clone())),
            ..App::default()
        };
        let (preferences, _) = mpsc::channel(1);
        let (release_checks, _) = mpsc::channel(1);
        let (install_events, _) = mpsc::unbounded_channel();
        deferred.handle_update_settings_key(
            KeyCode::Esc,
            &preferences,
            &release_checks,
            &install_events,
        );
        assert!(!deferred_path.exists());
        assert!(deferred.update_plan.is_none());

        let retry_path = directory.path().join("retry-stage");
        std::fs::write(&retry_path, b"staged").expect("write retry stage");
        let mut retry = App {
            update_available: Some(AvailableUpdate {
                version: "0.2.1".to_owned(),
                channel: crate::storage::UpdateChannel::Stable,
                commit: None,
                notes: None,
            }),
            update_plan: Some(staged_update_plan(retry_path.clone())),
            ..App::default()
        };
        retry.begin_install(&install_events);
        assert!(!retry_path.exists());

        let old_path = directory.path().join("old-stage");
        let new_path = directory.path().join("new-stage");
        std::fs::write(&old_path, b"old").expect("write old stage");
        std::fs::write(&new_path, b"new").expect("write replacement stage");
        let mut replacement = App {
            overlay: Some(Overlay::Updates),
            update_plan: Some(staged_update_plan(old_path.clone())),
            ..App::default()
        };
        replacement.handle_install_event(InstallEvent::Ready(staged_update_plan(new_path.clone())));
        assert!(!old_path.exists());
        assert!(new_path.exists());
        drop(replacement);
        assert!(!new_path.exists());
    }

    #[test]
    fn staged_update_is_kept_only_when_restart_ownership_is_transferred() {
        let directory = local_stage_directory();
        let staged = directory.path().join("restart-stage");
        std::fs::write(&staged, b"staged").expect("write restart stage");
        let cleanup = StagedUpdateCleanup {
            staged: Some(staged.clone()),
            preserve: true,
        };

        drop(cleanup);
        assert!(staged.exists());
        std::fs::remove_file(staged).expect("remove preserved test stage");
    }

    #[test]
    fn first_run_setup_exposes_settings_and_persists_dismissal() {
        let mut app = App {
            overlay: Some(Overlay::FirstRun),
            ..App::default()
        };
        let (commands, _) = mpsc::channel(1);
        let (preferences, mut saved) = mpsc::channel(2);
        let (release_checks, _) = mpsc::channel(1);
        let (install_events, _) = mpsc::unbounded_channel();

        app.handle_event(
            Event::Key(crossterm::event::KeyEvent::new(
                KeyCode::Char('S'),
                KeyModifiers::NONE,
            )),
            &commands,
            &preferences,
            &release_checks,
            &install_events,
        );
        assert_eq!(app.overlay, Some(Overlay::Settings));
        assert!(app.preferences.setup_dismissed);
        assert!(
            saved
                .try_recv()
                .expect("first-run dismissal saved")
                .setup_dismissed
        );
    }

    #[test]
    fn post_update_welcome_is_dismissed_once_and_retains_notes() {
        let mut app = App {
            overlay: Some(Overlay::Welcome),
            preferences: Preferences {
                pending_welcome: true,
                latest_release_notes: Some("Short release notes".to_owned()),
                setup_dismissed: true,
                ..Preferences::default()
            },
            ..App::default()
        };
        let (commands, _) = mpsc::channel(1);
        let (preferences, mut saved) = mpsc::channel(1);
        let (release_checks, _) = mpsc::channel(1);
        let (install_events, _) = mpsc::unbounded_channel();

        app.handle_event(
            Event::Key(crossterm::event::KeyEvent::new(
                KeyCode::Enter,
                KeyModifiers::NONE,
            )),
            &commands,
            &preferences,
            &release_checks,
            &install_events,
        );

        assert_eq!(app.overlay, None);
        assert!(!app.preferences.pending_welcome);
        assert_eq!(
            app.preferences.latest_release_notes.as_deref(),
            Some("Short release notes")
        );
        assert!(
            !saved
                .try_recv()
                .expect("welcome dismissal persisted")
                .pending_welcome
        );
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
