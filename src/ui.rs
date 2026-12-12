use chrono::Utc;
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Tabs, Wrap},
};

use crate::{
    app::{App, Overlay, Screen},
    domain::{DataFreshness, Fixture, LineupPlayer, MatchEventKind, MatchStatus},
};

const MUTED: Color = Color::Rgb(146, 160, 179);
const TEXT: Color = Color::Rgb(231, 238, 247);
const GREEN: Color = Color::Rgb(65, 212, 145);
const FIELD: Color = Color::Rgb(112, 190, 126);
const BORDER: Color = Color::Rgb(64, 148, 85);
const AMBER: Color = Color::Rgb(255, 190, 92);
const RED: Color = Color::Rgb(255, 111, 121);

pub fn render(frame: &mut Frame<'_>, app: &App) {
    let areas = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(0),
            Constraint::Length(1),
        ])
        .split(frame.area());

    render_header(frame, app, areas[0]);
    match app.screen {
        Screen::Home => render_home(frame, app, areas[1]),
        Screen::Fixtures => render_fixtures(frame, app, areas[1]),
        Screen::MatchCenter => render_match_center(frame, app, areas[1]),
    }

    render_footer(frame, app, areas[2]);

    match app.overlay {
        Some(Overlay::Help) => render_help(frame, frame.area()),
        Some(Overlay::Search) => render_search(frame, app, frame.area()),
        Some(Overlay::WatchOptions) => render_watch_options(frame, app, frame.area()),
        Some(Overlay::Reminder) => render_reminder(frame, app, frame.area()),
        Some(Overlay::Competitions) => render_competitions(frame, app, frame.area()),
        Some(Overlay::Updates) => render_updates(frame, app, frame.area()),
        Some(Overlay::Settings) => render_settings(frame, app, frame.area()),
        Some(Overlay::Welcome) => render_welcome(frame, app, frame.area()),
        Some(Overlay::FirstRun) => render_first_run(frame, app, frame.area()),
        None => {}
    }
}

fn render_header(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let titles = ["Home", "Fixtures"];
    let selected = match app.screen {
        Screen::Home | Screen::MatchCenter => 0,
        Screen::Fixtures => 1,
    };
    let header = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(22), Constraint::Min(0)])
        .split(area);
    let source = if app.is_demo_mode() {
        "MOCK"
    } else {
        "FOOTBALL"
    };

    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                " SPORT",
                Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "UI ",
                Style::default().fg(GREEN).add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!("● {source}"), Style::default().fg(MUTED)),
        ]))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(BORDER)),
        ),
        header[0],
    );
    frame.render_widget(
        Tabs::new(titles)
            .select(selected)
            .style(Style::default().fg(MUTED))
            .highlight_style(
                Style::default()
                    .fg(GREEN)
                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
            )
            .divider("  ")
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(BORDER)),
            ),
        header[1],
    );
}

fn render_home(frame: &mut Frame<'_>, app: &App, area: Rect) {
    if app.preferences.compact_display || area.height < 7 || area.width < 42 {
        render_compact(frame, app, area);
        return;
    }
    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(4), Constraint::Min(0)])
        .split(area);
    render_data_status(frame, app, layout[0]);

    let content = if area.width < 90 {
        Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(60), Constraint::Percentage(40)])
            .split(layout[1])
    } else {
        Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(68), Constraint::Percentage(32)])
            .split(layout[1])
    };
    render_match_lists(frame, app, content[0]);
    render_following(frame, app, content[1]);
}

fn render_data_status(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let freshness = app.freshness;
    let color = match freshness {
        DataFreshness::Fresh => GREEN,
        DataFreshness::Cached | DataFreshness::Offline => AMBER,
        DataFreshness::ApiError => RED,
        DataFreshness::Loading => FIELD,
        DataFreshness::Empty => MUTED,
        DataFreshness::Demo => AMBER,
    };
    let updated = app
        .last_updated
        .map(|instant| {
            let seconds = Utc::now()
                .signed_duration_since(instant)
                .num_seconds()
                .max(0);
            format!("updated {seconds}s ago")
        })
        .unwrap_or_else(|| "no successful provider update yet".to_owned());
    let date = app.current_date.format("%a %d %b %Y UTC").to_string();
    let filter = filter_label(app);
    let source = if app.is_demo_mode() {
        "illustrative fixtures"
    } else {
        &app.data_source
    };
    let mut lines = vec![Line::from(vec![
        Span::styled(
            format!(" {} ", freshness.label()),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!(" · {date} · {updated}"), Style::default().fg(MUTED)),
        Span::styled(format!(" · {source}"), Style::default().fg(MUTED)),
        Span::styled(format!(" · {filter}"), Style::default().fg(FIELD)),
    ])];
    if let Some(message) = &app.provider_message {
        lines.push(Line::from(Span::styled(
            message.clone(),
            Style::default().fg(if freshness == DataFreshness::Cached {
                AMBER
            } else {
                RED
            }),
        )));
    }
    frame.render_widget(
        Paragraph::new(Text::from(lines))
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(BORDER)),
            )
            .wrap(Wrap { trim: true }),
        area,
    );
}

fn render_match_lists(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let sections = if area.height >= 12 {
        Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(52), Constraint::Percentage(48)])
            .split(area)
    } else {
        Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(100), Constraint::Length(0)])
            .split(area)
    };

    let visible = app.visible_fixtures();
    let live: Vec<_> = if app.live_feed_enabled {
        app.live_fixtures.iter().collect()
    } else {
        visible
            .iter()
            .filter(|fixture| fixture.is_live())
            .copied()
            .collect()
    };
    let upcoming: Vec<_> = visible
        .iter()
        .filter(|fixture| !fixture.is_live())
        .copied()
        .collect();
    if !app.freshness.fixtures_visible() && live.is_empty() {
        let message = app
            .live_feed_message
            .as_deref()
            .or(app.provider_message.as_deref())
            .unwrap_or(
                "No fixtures for this date or filter. Press S for Settings or reset filters.",
            );
        frame.render_widget(
            Paragraph::new(message)
                .alignment(Alignment::Center)
                .style(Style::default().fg(MUTED))
                .block(panel("MATCHES")),
            sections[0],
        );
        return;
    }

    if live.is_empty() && app.live_feed_enabled {
        let title = if app.live_feed_stale {
            "LIVE NOW · STALE"
        } else {
            "LIVE NOW · API-FOOTBALL"
        };
        frame.render_widget(
            Paragraph::new(
                app.live_feed_message
                    .as_deref()
                    .unwrap_or("No confirmed live fixtures returned by API-Football."),
            )
            .style(Style::default().fg(MUTED))
            .wrap(Wrap { trim: true })
            .block(panel(title)),
            sections[0],
        );
    } else if live.is_empty() {
        let message = app
            .live_feed_message
            .as_deref()
            .unwrap_or("No confirmed live fixtures are available from the selected provider.");
        frame.render_widget(
            Paragraph::new(message)
                .style(Style::default().fg(MUTED))
                .wrap(Wrap { trim: true })
                .block(panel("LIVE NOW · NOT CONFIGURED")),
            sections[0],
        );
    } else {
        let title = if app.live_feed_enabled {
            let checked = app
                .live_updated_at
                .map(|updated_at| updated_at.format("%H:%M UTC").to_string())
                .unwrap_or_else(|| "time unknown".to_owned());
            if app.live_feed_stale {
                format!("LAST KNOWN LIVE · STALE · checked {checked}")
            } else {
                format!(
                    "LIVE NOW · API-FOOTBALL · {} · checked {checked} · coverage unknown",
                    live.len()
                )
            }
        } else {
            "LIVE NOW".to_owned()
        };
        render_fixture_group(frame, app, &title, &live, sections[0]);
    }
    if sections[1].height > 0 {
        if upcoming.is_empty() {
            let message = if visible.is_empty() {
                format!(
                    "No matches for {} with filters: {}. Press S for Settings and choose Reset filters.",
                    app.current_date,
                    active_filter_summary(app)
                )
            } else {
                format!(
                    "No other fixtures match {} with the current filters.",
                    app.current_date
                )
            };
            frame.render_widget(
                Paragraph::new(message)
                    .style(Style::default().fg(MUTED))
                    .wrap(Wrap { trim: true })
                    .block(panel("OTHER FIXTURES")),
                sections[1],
            );
        } else {
            render_fixture_group(frame, app, "OTHER FIXTURES", &upcoming, sections[1]);
        }
    }
}

fn render_fixture_group(
    frame: &mut Frame<'_>,
    app: &App,
    title: &str,
    fixtures: &[&Fixture],
    area: Rect,
) {
    let widths = team_name_widths(fixtures);
    let items: Vec<ListItem<'_>> = fixtures
        .iter()
        .map(|fixture| {
            let selected = app
                .selected_fixture()
                .is_some_and(|selected| std::ptr::eq(selected, *fixture));
            ListItem::new(fixture_line(app, fixture, selected, widths))
        })
        .collect();
    let mut state = ListState::default();
    state.select(fixtures.iter().position(|fixture| {
        app.selected_fixture()
            .is_some_and(|selected| std::ptr::eq(selected, *fixture))
    }));
    let list = List::new(items)
        .highlight_style(Style::default().fg(GREEN).add_modifier(Modifier::BOLD))
        .highlight_symbol("")
        .block(panel(title));
    frame.render_stateful_widget(list, area, &mut state);
}

#[derive(Clone, Copy)]
struct TeamNameWidths {
    home: usize,
    away: usize,
}

fn team_name_widths(fixtures: &[&Fixture]) -> TeamNameWidths {
    TeamNameWidths {
        home: fixtures
            .iter()
            .map(|fixture| fixture.home.name.chars().count())
            .max()
            .unwrap_or_default(),
        away: fixtures
            .iter()
            .map(|fixture| fixture.away.name.chars().count())
            .max()
            .unwrap_or_default(),
    }
}

fn fixture_line(
    app: &App,
    fixture: &Fixture,
    selected: bool,
    widths: TeamNameWidths,
) -> Line<'static> {
    let home_score = score_part(fixture.score.home);
    let away_score = score_part(fixture.score.away);
    let score = format!(
        "{:<home_width$} {:>2} - {:<2} {:<away_width$}",
        fixture.home.name,
        home_score,
        away_score,
        fixture.away.name,
        home_width = widths.home,
        away_width = widths.away,
    );
    let status = app.fixture_status_label(fixture);
    let goal_hint = fixture
        .events
        .iter()
        .rev()
        .find(|event| matches!(event.kind, MatchEventKind::Goal))
        .map(|event| format!("  ·  {} {}", event.description, event.minute))
        .unwrap_or_default();
    let countdown = app
        .kickoff_countdown(fixture)
        .map(|value| format!("  ·  {value}"))
        .unwrap_or_default();
    let reminder = if app.has_reminder(fixture) {
        "  ·  REMINDER"
    } else {
        ""
    };
    let event_hint = format!("{goal_hint}{countdown}{reminder}");
    let marker = if selected { "› " } else { "  " };
    let marker_color = if selected { GREEN } else { MUTED };
    let spans = vec![
        Span::styled(marker, Style::default().fg(marker_color)),
        Span::styled(
            format!("{score}  │ "),
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        ),
        Span::styled(status, Style::default().fg(GREEN)),
        Span::styled(event_hint, Style::default().fg(MUTED)),
    ];
    Line::from(spans)
}

fn fixture_score_text(fixture: &Fixture) -> String {
    format!(
        "{} {} - {} {}",
        fixture.home.name,
        score_part(fixture.score.home),
        score_part(fixture.score.away),
        fixture.away.name
    )
}

fn score_part(score: Option<u16>) -> String {
    score
        .map(|value| value.to_string())
        .unwrap_or_else(|| "–".to_owned())
}

fn filter_label(app: &App) -> String {
    let competition = app
        .competition_filter
        .and_then(|id| {
            app.competitions
                .iter()
                .find(|competition| competition.id == id)
                .map(|competition| competition.name.as_str())
        })
        .unwrap_or(if app.data_source.starts_with("OpenLigaDB") {
            "Configured league"
        } else {
            "All competitions"
        });
    let team = app
        .team_filter
        .and_then(|id| {
            app.fixtures.iter().find_map(|fixture| {
                if fixture.home.id == id {
                    Some(fixture.home.name.as_str())
                } else if fixture.away.id == id {
                    Some(fixture.away.name.as_str())
                } else {
                    None
                }
            })
        })
        .unwrap_or("All teams");
    format!("{competition} / {team} / {}", app.match_filter.label())
}

fn active_filter_summary(app: &App) -> String {
    let mut filters = vec![filter_label(app)];
    if app.preferences.live_only {
        filters.push("live only".to_owned());
    }
    if app.preferences.followed_only {
        filters.push("followed only".to_owned());
    }
    if !app.search_query.is_empty() {
        filters.push(format!("search: {}", app.search_query));
    }
    filters.join(" · ")
}

fn render_following(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let mut lines = vec![Line::from(Span::styled(
        "Following",
        Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
    ))];
    for name in app
        .preferences
        .followed_teams
        .iter()
        .filter_map(|id| {
            app.fixtures
                .iter()
                .find(|fixture| fixture.home.id == *id || fixture.away.id == *id)
                .map(|fixture| {
                    let team = if fixture.home.id == *id {
                        &fixture.home
                    } else {
                        &fixture.away
                    };
                    team.name.as_str()
                })
        })
        .take(3)
    {
        lines.push(Line::from(format!("♥ {name}")));
    }
    for name in app
        .preferences
        .followed_competitions
        .iter()
        .filter_map(|id| {
            app.fixtures
                .iter()
                .find(|fixture| fixture.competition.id == *id)
                .map(|fixture| fixture.competition.name.as_str())
        })
        .take(2)
    {
        lines.push(Line::from(format!("♥ {name}")));
    }
    if app.preferences.followed_teams.is_empty() && app.preferences.followed_competitions.is_empty()
    {
        lines.push(Line::from(Span::styled(
            "No favorites yet",
            Style::default().fg(MUTED),
        )));
    }
    lines.extend([
        Line::from(""),
        Line::from(Span::styled(
            format!(
                "Filters: {} · {} · {}",
                filter_label(app),
                if app.preferences.live_only {
                    "Live"
                } else {
                    "All status"
                },
                if app.preferences.followed_only {
                    "Following only"
                } else {
                    "All matches"
                }
            ),
            Style::default().fg(FIELD),
        )),
        Line::from(Span::styled(
            format!(
                "Search: {}",
                if app.search_query.is_empty() {
                    "none"
                } else {
                    &app.search_query
                }
            ),
            Style::default().fg(MUTED),
        )),
        Line::from(Span::styled(
            format!("Timezone: {:?}", app.preferences.timezone),
            Style::default().fg(MUTED),
        )),
        Line::from(Span::styled(
            if app.is_demo_mode() {
                "Set FOOTBALL_DATA_TOKEN for live data"
            } else {
                "Match details depend on plan access"
            },
            Style::default().fg(MUTED),
        )),
    ]);
    if let Some(message) = &app.preference_message {
        lines.push(Line::from(Span::styled(
            message.clone(),
            Style::default().fg(AMBER),
        )));
    }
    frame.render_widget(
        Paragraph::new(Text::from(lines))
            .block(panel("BROWSE MATCHDAY"))
            .wrap(Wrap { trim: true }),
        area,
    );
}

fn render_fixtures(frame: &mut Frame<'_>, app: &App, area: Rect) {
    if app.freshness == DataFreshness::Empty {
        let message = app.provider_message.as_deref().map(str::to_owned).unwrap_or_else(|| {
            format!(
                "No fixtures for {} with filters: {}. Press S for Settings and choose Reset filters.",
                app.current_date,
                active_filter_summary(app)
            )
        });
        frame.render_widget(
            Paragraph::new(message)
                .style(Style::default().fg(MUTED))
                .block(panel(format!(
                    "FIXTURES · {} · {}",
                    app.current_date,
                    filter_label(app)
                )))
                .wrap(Wrap { trim: true }),
            area,
        );
        return;
    }
    if !app.freshness.fixtures_visible() {
        render_data_status(frame, app, area);
        return;
    }
    let fixtures = app.visible_fixtures();
    if fixtures.is_empty() {
        let message = if app.fixtures.is_empty() {
            app.provider_message
                .as_deref()
                .unwrap_or("No fixtures were returned for this date.")
                .to_owned()
        } else {
            format!(
                "No matches for {} with filters: {}. Press S for Settings and choose Reset filters.",
                app.current_date,
                active_filter_summary(app)
            )
        };
        frame.render_widget(
            Paragraph::new(message)
                .style(Style::default().fg(MUTED))
                .block(panel(format!(
                    "FIXTURES · {} · {}",
                    app.current_date,
                    filter_label(app)
                )))
                .wrap(Wrap { trim: true }),
            area,
        );
        return;
    }
    let items: Vec<ListItem<'_>> = fixtures
        .iter()
        .enumerate()
        .map(|(index, fixture)| {
            let marker = if index == app.selected { "› " } else { "  " };
            let countdown = app
                .kickoff_countdown(fixture)
                .map(|value| format!(" · {value}"))
                .unwrap_or_default();
            let reminder = if app.has_reminder(fixture) {
                " · reminder"
            } else {
                ""
            };
            let width = area.width.saturating_sub(2).max(1) as usize;
            let mut lines = if area.width < 84 {
                let mut lines = wrap_text(&format!("{marker}{}", fixture.competition.name), width);
                lines.extend(wrap_text(
                    &format!("  {} - {}", fixture.home.name, fixture.away.name),
                    width,
                ));
                lines.extend(wrap_text(
                    &format!(
                        "  {}{}{}",
                        app.fixture_status_label(fixture),
                        countdown,
                        reminder
                    ),
                    width,
                ));
                lines
            } else {
                wrap_text(
                    &format!(
                        "{marker}{} · {} - {} · {}{}{}",
                        fixture.competition.name,
                        fixture.home.name,
                        fixture.away.name,
                        app.fixture_status_label(fixture),
                        countdown,
                        reminder
                    ),
                    width,
                )
            };
            if lines.is_empty() {
                lines.push(String::new());
            }
            ListItem::new(
                lines
                    .into_iter()
                    .map(|line| Line::from(line).style(Style::default().fg(TEXT)))
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    let mut state = ListState::default();
    state.select(Some(app.selected));
    frame.render_stateful_widget(
        List::new(items)
            .highlight_style(Style::default().fg(GREEN).add_modifier(Modifier::BOLD))
            .block(panel(format!(
                "FIXTURES · {} · {:?} · {}{}{}",
                app.current_date,
                app.preferences.timezone,
                filter_label(app),
                if app.search_query.is_empty() {
                    ""
                } else {
                    " · search: "
                },
                app.search_query
            ))),
        area,
        &mut state,
    );
}

fn wrap_text(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let word_len = word.chars().count();
        if !line.is_empty() && line.chars().count() + 1 + word_len > width {
            lines.push(std::mem::take(&mut line));
        }
        if word_len > width {
            let mut chunk = String::new();
            for character in word.chars() {
                if chunk.chars().count() == width {
                    if !line.is_empty() {
                        lines.push(std::mem::take(&mut line));
                    }
                    lines.push(std::mem::take(&mut chunk));
                }
                chunk.push(character);
            }
            if !chunk.is_empty() {
                line.push_str(&chunk);
            }
        } else {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

fn render_match_center(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let Some(fixture) = app.selected_fixture() else {
        frame.render_widget(
            Paragraph::new(
                app.provider_message
                    .as_deref()
                    .unwrap_or("No match selected. Try another date or filter."),
            )
            .style(Style::default().fg(MUTED))
            .wrap(Wrap { trim: true }),
            area,
        );
        return;
    };
    if !app.freshness.fixtures_visible() && !app.live_feed_enabled {
        frame.render_widget(
            Paragraph::new(
                app.provider_message
                    .as_deref()
                    .unwrap_or(app.freshness.label()),
            )
            .alignment(Alignment::Center)
            .style(Style::default().fg(MUTED))
            .block(panel("MATCH CENTER")),
            area,
        );
        return;
    }
    if app.preferences.compact_display || area.height < 8 || area.width < 50 {
        render_match_compact(frame, fixture, app, area);
        return;
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(6),
            Constraint::Min(0),
            Constraint::Length(6),
        ])
        .split(area);
    render_scoreboard(frame, fixture, app, chunks[0]);
    let middle = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
        .split(chunks[1]);
    if app.show_lineups {
        render_lineups(frame, fixture, middle[0]);
    } else {
        render_events(frame, fixture, middle[0]);
    }
    render_stats(frame, fixture, middle[1]);
    render_match_footer(frame, app, fixture, chunks[2]);
}

fn render_scoreboard(frame: &mut Frame<'_>, fixture: &Fixture, app: &App, area: Rect) {
    let (state, color) = match fixture.status {
        MatchStatus::Live { .. } => ("LIVE", GREEN),
        MatchStatus::HalfTime => ("HALF-TIME", GREEN),
        MatchStatus::Scheduled => ("UPCOMING", FIELD),
        MatchStatus::FullTime => ("FULL-TIME", MUTED),
        MatchStatus::Delayed(_) => ("DELAYED", AMBER),
    };
    let text = Text::from(vec![
        Line::from(Span::styled(
            format!(
                "{} · {}",
                fixture.competition.name, fixture.competition.country
            ),
            Style::default().fg(MUTED),
        )),
        Line::from(vec![
            Span::styled(
                format!(
                    "{}   {} - {}   {}",
                    fixture.home.name,
                    score_part(fixture.score.home),
                    score_part(fixture.score.away),
                    fixture.away.name
                ),
                Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("   {}", app.fixture_status_label(fixture)),
                Style::default().fg(color),
            ),
        ]),
        Line::from(Span::styled(
            state,
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        )),
    ]);
    frame.render_widget(
        Paragraph::new(text)
            .alignment(Alignment::Center)
            .block(panel("MATCH CENTER")),
        area,
    );
}

fn render_events(frame: &mut Frame<'_>, fixture: &Fixture, area: Rect) {
    let mut lines = vec![Line::from(Span::styled(
        "MATCH EVENTS · v lineups",
        Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
    ))];
    if fixture.events.is_empty() {
        lines.push(Line::from(Span::styled(
            "No events supplied",
            Style::default().fg(MUTED),
        )));
    } else {
        for event in &fixture.events {
            let (icon, color) = match event.kind {
                MatchEventKind::Goal => ("GOAL", GREEN),
                MatchEventKind::YellowCard => ("YELLOW", AMBER),
                MatchEventKind::RedCard => ("RED", RED),
                MatchEventKind::Substitution => ("SUB", FIELD),
            };
            lines.push(Line::from(vec![
                Span::styled(format!("{:>5} ", event.minute), Style::default().fg(MUTED)),
                Span::styled(format!("{icon:<7} "), Style::default().fg(color)),
                Span::styled(
                    format!("{} · {}", event.description, event.team_code),
                    Style::default().fg(TEXT),
                ),
            ]));
        }
    }
    frame.render_widget(
        Paragraph::new(Text::from(lines))
            .block(panel("EVENTS"))
            .wrap(Wrap { trim: true }),
        area,
    );
}

fn render_lineups(frame: &mut Frame<'_>, fixture: &Fixture, area: Rect) {
    let mut lines = vec![Line::from(Span::styled(
        "LINEUPS · v events",
        Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
    ))];
    add_team_lineup(&mut lines, &fixture.home.name, &fixture.home_lineup);
    add_team_lineup(&mut lines, &fixture.away.name, &fixture.away_lineup);
    if fixture.home_lineup.is_empty() && fixture.away_lineup.is_empty() {
        lines.push(Line::from(Span::styled(
            "Lineups not supplied for this match or plan.",
            Style::default().fg(MUTED),
        )));
    }
    frame.render_widget(
        Paragraph::new(Text::from(lines))
            .block(panel("LINEUPS"))
            .wrap(Wrap { trim: true }),
        area,
    );
}

fn add_team_lineup<'a>(lines: &mut Vec<Line<'a>>, code: &str, players: &[LineupPlayer]) {
    if players.is_empty() {
        return;
    }
    lines.push(Line::from(Span::styled(
        code.to_owned(),
        Style::default().fg(FIELD).add_modifier(Modifier::BOLD),
    )));
    for player in players.iter().take(18) {
        let shirt = player
            .shirt_number
            .map(|number| format!("{number:>2}"))
            .unwrap_or_else(|| "  ".to_owned());
        let role = player
            .position
            .as_deref()
            .map(|position| format!(" · {position}"))
            .unwrap_or_default();
        let substitute = if player.is_substitute { " (bench)" } else { "" };
        lines.push(Line::from(format!(
            "{shirt}  {}{role}{substitute}",
            player.name
        )));
    }
}

fn render_stats(frame: &mut Frame<'_>, fixture: &Fixture, area: Rect) {
    let mut lines = vec![Line::from(Span::styled(
        format!("{}  —  {}", fixture.home.name, fixture.away.name),
        Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
    ))];
    if fixture.statistics.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "Statistics not supplied for this match or plan.",
            Style::default().fg(MUTED),
        )));
    } else {
        for statistic in &fixture.statistics {
            lines.push(Line::from(vec![
                Span::styled(
                    format!("{:<18}", statistic.name),
                    Style::default().fg(MUTED),
                ),
                Span::styled(
                    format!("{:>6}  {:>6}", statistic.home, statistic.away),
                    Style::default().fg(TEXT),
                ),
            ]));
        }
    }
    frame.render_widget(
        Paragraph::new(Text::from(lines))
            .block(panel("MATCH STATISTICS"))
            .wrap(Wrap { trim: true }),
        area,
    );
}

fn render_match_footer(frame: &mut Frame<'_>, app: &App, fixture: &Fixture, area: Rect) {
    let color = if app.freshness.is_warning() {
        AMBER
    } else {
        MUTED
    };
    let source = if app.is_demo_mode() {
        "Mock data"
    } else {
        &app.data_source
    };
    let text = format!(
        "{} · {} vs {} · {source}",
        app.freshness.label(),
        fixture.home.name,
        fixture.away.name,
    );
    let stream_status = app.stream_resolution(fixture).message();
    let mut lines = vec![
        Line::from(text),
        Line::from(Span::styled(stream_status, Style::default().fg(FIELD))),
        Line::from(format!(
            "Commentary preference: {} · availability not reported",
            app.preferences
                .commentary_language
                .map_or("None".to_owned(), |language| language.label().to_owned())
        )),
    ];
    if let Some(message) = &app.stream_message {
        lines.push(Line::from(Span::styled(
            message.clone(),
            Style::default().fg(if message.starts_with("Could not") {
                RED
            } else {
                MUTED
            }),
        )));
    }
    if let Some(message) = &app.provider_message {
        lines.push(Line::from(Span::styled(
            message.clone(),
            Style::default().fg(AMBER),
        )));
    }
    frame.render_widget(
        Paragraph::new(Text::from(lines))
            .style(Style::default().fg(color))
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(BORDER)),
            )
            .wrap(Wrap { trim: true }),
        area,
    );
}

fn render_compact(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let mut lines = vec![
        Line::from(Span::styled(
            "SPORTUI · MATCHDAY",
            Style::default().fg(GREEN).add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            format!("{} · {}", app.freshness.label(), app.current_date),
            Style::default().fg(MUTED),
        )),
    ];
    let visible = app.visible_fixtures();
    let fixtures: Vec<_> = if app.live_feed_enabled {
        app.live_fixtures
            .iter()
            .chain(visible.iter().copied())
            .collect()
    } else {
        visible.to_vec()
    };
    let widths = team_name_widths(&fixtures);
    for fixture in fixtures.iter().take(5) {
        let selected = app
            .selected_fixture()
            .is_some_and(|selected| std::ptr::eq(selected, *fixture));
        lines.push(fixture_line(app, fixture, selected, widths));
    }
    if fixtures.is_empty() {
        lines.push(Line::from(Span::styled(
            format!(
                "No fixtures match {} / {}.",
                app.current_date,
                active_filter_summary(app)
            ),
            Style::default().fg(MUTED),
        )));
        if !app.live_feed_enabled
            && let Some(message) = &app.live_feed_message
        {
            lines.push(Line::from(Span::styled(
                message.clone(),
                Style::default().fg(AMBER),
            )));
        }
    }
    lines.push(Line::from(Span::styled(
        "Resize wider for full view · ? help · q quit",
        Style::default().fg(MUTED),
    )));
    frame.render_widget(
        Paragraph::new(Text::from(lines))
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(BORDER)),
            )
            .wrap(Wrap { trim: true }),
        area,
    );
}

fn render_match_compact(frame: &mut Frame<'_>, fixture: &Fixture, app: &App, area: Rect) {
    let stream_status = app.stream_resolution(fixture).message();
    let text = Text::from(vec![
        Line::from(Span::styled(
            "MATCH CENTER",
            Style::default().fg(GREEN).add_modifier(Modifier::BOLD),
        )),
        Line::from(format!(
            "{} · {}",
            fixture.competition.name,
            app.fixture_status_label(fixture)
        )),
        Line::from(Span::styled(
            fixture_score_text(fixture),
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        )),
        Line::from(app.freshness.label()),
        Line::from(stream_status),
        Line::from(format!(
            "Commentary preference: {} · tracks not reported",
            app.preferences
                .commentary_language
                .map_or("None".to_owned(), |language| language.label().to_owned())
        )),
        app.stream_message
            .as_deref()
            .map(Line::from)
            .unwrap_or_else(|| Line::from("")),
        Line::from("Esc: back · ?: help · q: quit"),
    ]);
    frame.render_widget(
        Paragraph::new(text)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(BORDER)),
            )
            .wrap(Wrap { trim: true }),
        area,
    );
}

fn render_footer(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let actions = if area.width < 90 {
        "S Settings · U Updates · ? Help · q Quit"
    } else {
        match app.screen {
            Screen::Home | Screen::Fixtures => {
                "↑↓ Select · Enter Match · c League · s Status · [ ] Date · S Settings · U Updates"
            }
            Screen::MatchCenter => {
                "Esc Back · v Events · w Watch options · b Configured page · m Reminder · ? Help"
            }
        }
    };
    frame.render_widget(
        Paragraph::new(actions)
            .style(Style::default().fg(MUTED))
            .alignment(Alignment::Center),
        area,
    );
}

fn render_help(frame: &mut Frame<'_>, area: Rect) {
    let popup = centered_rect(84, 88, area);
    frame.render_widget(Clear, popup);
    let text = Text::from(vec![
        Line::from(Span::styled(
            "KEYBOARD & MOUSE",
            Style::default().fg(GREEN).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from("↑ / ↓ or j / k  Select · Enter open match · Esc Home"),
        Line::from("h / 1 Home · f / 2 Fixtures"),
        Line::from("c League catalog · t Cycle team · s Status · [ / ] Change date"),
        Line::from("/ Search · l Live-only · o Followed-only"),
        Line::from("y / Y Follow home / away team · C Follow competition"),
        Line::from("z Toggle local / UTC time · m Toggle kickoff reminder"),
        Line::from(
            "g Cycle commentary-language preference in match center (not a confirmed track)",
        ),
        Line::from(
            "v Events / lineups · w Official watch options · b Configured provider page · r Refresh",
        ),
        Line::from(
            "S Settings · U Update settings · u Check selected release channel · W What's New",
        ),
        Line::from(
            "No in-app video, picture/audio EQ, or upscaling; provider pages open in a browser",
        ),
        Line::from("d Demo states · ? Help · q Quit"),
        Line::from("Mouse wheel Select · click Open selected match"),
        Line::from(""),
        Line::from(Span::styled(
            "OpenLigaDB is default; FOOTBALL_DATA_TOKEN selects football-data.org. Set SPORTUI_DATA_PROVIDER=demo for mock fixtures.",
            Style::default().fg(MUTED),
        )),
        Line::from(Span::styled(
            "Optional authorized links: SPORTUI_STREAM_URL_<fixture-id>=https://...",
            Style::default().fg(MUTED),
        )),
    ]);
    frame.render_widget(
        Paragraph::new(text)
            .block(
                Block::default()
                    .title(" HELP ")
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(GREEN)),
            )
            .wrap(Wrap { trim: true }),
        popup,
    );
}

fn render_watch_options(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let popup = centered_rect(82, 78, area);
    frame.render_widget(Clear, popup);

    let providers = crate::providers::viewing::catalog();
    let region = app
        .preferences
        .viewing_region
        .as_deref()
        .unwrap_or("Not selected");
    let match_title = app
        .selected_fixture()
        .map(|fixture| format!("{} vs {}", fixture.home.name, fixture.away.name))
        .unwrap_or_else(|| "No match selected".to_owned());
    let region_text = if app.watch_region_editing {
        format!("{}_", app.watch_region_input)
    } else {
        region.to_owned()
    };
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(5),
            Constraint::Length(10),
            Constraint::Length(3),
        ])
        .split(popup);

    frame.render_widget(
        Paragraph::new(vec![
            Line::from(Span::styled(
                format!("Match: {match_title}"),
                Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
            )),
            Line::from(format!("Region: {region_text}")),
        ])
        .block(panel("WATCH OPTIONS · official pages · no SportUI API key")),
        rows[0],
    );

    let items = providers
        .iter()
        .map(|provider| {
            ListItem::new(format!(
                "{} · {} · {}",
                provider.display_name,
                provider.event_availability.label(),
                provider.access_model.label()
            ))
        })
        .collect::<Vec<_>>();
    let mut state = ListState::default();
    if !providers.is_empty() {
        state.select(Some(app.watch_provider_index.min(providers.len() - 1)));
    }
    frame.render_stateful_widget(
        List::new(items)
            .highlight_style(Style::default().fg(GREEN).add_modifier(Modifier::BOLD))
            .highlight_symbol("› ")
            .block(panel(
                "PROVIDER PAGES · match availability is not confirmed",
            )),
        rows[1],
        &mut state,
    );

    let selected = providers.get(app.watch_provider_index);
    let detail = selected
        .map(|provider| {
            let availability = app
                .selected_fixture()
                .map(|fixture| {
                    crate::providers::viewing::resolve_availability(
                        crate::providers::viewing::availability_records(),
                        provider.id,
                        fixture,
                        app.preferences.viewing_region.as_deref(),
                        Utc::now(),
                    )
                })
                .unwrap_or(crate::providers::viewing::AvailabilityStatus::NoListing);
            let territory_status = if provider.territories.is_empty() {
                "No territories verified".to_owned()
            } else if let Some(region) = app.preferences.viewing_region.as_deref() {
                if provider.territories.contains(&region) {
                    format!("Listed territory: {region}; event availability still unverified")
                } else {
                    format!("Not listed for selected territory: {region}")
                }
            } else {
                "Choose a region to check this provider's listed territories".to_owned()
            };
            let competition_status = if provider.competitions.is_empty() {
                "No competition coverage verified"
            } else {
                "Competition coverage is curated"
            };
            let listing = availability.listing();
            let access_model = listing
                .map(|listing| listing.access_model)
                .unwrap_or(provider.access_model);
            let account_status = listing.and_then(|listing| listing.account_required);
            let account_label = match account_status {
                Some(true) => " · account required",
                Some(false) => " · no account required",
                None => "",
            };
            let listing_evidence = listing
                .map(|listing| {
                    let mut details = format!(
                        "Verified {} · expires {}\nEvidence: {}",
                        listing.verified_at.format("%Y-%m-%d"),
                        listing.expires_at.format("%Y-%m-%d"),
                        listing.evidence_url
                    );
                    if let Some(terms_url) = &listing.terms_url {
                        details.push_str("\nTerms: ");
                        details.push_str(terms_url);
                    }
                    details
                })
                .unwrap_or_else(|| {
                    let review_status =
                        if crate::providers::viewing::provider_page_review_expired(
                            provider,
                            Utc::now().date_naive(),
                        ) {
                            "review expired"
                        } else {
                            "review current"
                        };
                    format!(
                        "Provider page reviewed {} · review due {} ({review_status})",
                        provider.last_verified_at, provider.review_expires_at
                    )
                });
            format!(
                "{}\nEvent: {} · Access: {}{} · Playback: browser only\n{territory_status} · {competition_status}\n{listing_evidence}\nNo match-specific stream is played by SportUI.",
                provider.display_name,
                availability.label(),
                access_model.label(),
                account_label
            )
        })
        .unwrap_or_else(|| "No curated official provider pages.".to_owned());
    frame.render_widget(
        Paragraph::new(detail)
            .block(panel("SELECTED PROVIDER"))
            .wrap(Wrap { trim: true }),
        rows[2],
    );

    let mut actions = if app.watch_region_editing {
        "Type 2-letter country code · Enter Save · Esc Cancel".to_owned()
    } else {
        "Enter Open page · r Set region · ↑↓ Select · Esc Close".to_owned()
    };
    if let Some(message) = &app.watch_message {
        actions.push_str(" · ");
        actions.push_str(message);
    }
    frame.render_widget(
        Paragraph::new(actions)
            .style(Style::default().fg(MUTED))
            .wrap(Wrap { trim: true })
            .block(panel("")),
        rows[3],
    );
}

fn render_updates(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let popup = centered_rect(88, 88, area);
    frame.render_widget(Clear, popup);

    let can_self_update =
        crate::updates::owned_install_path(&crate::updates::current_target()).is_ok();
    let installed_channel = crate::updates::current_channel();
    let current_version = crate::updates::current_version();
    let last_checked = app
        .preferences
        .update_last_checked
        .as_deref()
        .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
        .map(|value| value.format("%Y-%m-%d %H:%M:%S %:z").to_string())
        .unwrap_or_else(|| "Never".to_owned());
    let mut lines = vec![
        Line::from(Span::styled(
            "UPDATES",
            Style::default().fg(GREEN).add_modifier(Modifier::BOLD),
        )),
        Line::from(format!(
            "Installed: {current_version} · {installed_channel} · {}",
            crate::updates::current_target()
        )),
        Line::from(format!(
            "Release channel: {} · Mode: {} · Check at startup: {}",
            app.preferences.update_channel.label(),
            app.preferences.update_mode.label(),
            if app.preferences.update_check_on_startup {
                "On"
            } else {
                "Off"
            }
        )),
    ];
    if let Some(state) = &app.update_install_state {
        let status = match state {
            crate::updates::InstallState::Downloading => {
                let (received, total) = app.update_progress;
                let progress = total
                    .map(|total| format!(" · {}%", received.saturating_mul(100) / total.max(1)))
                    .unwrap_or_default();
                format!("Downloading: {received} bytes{progress}")
            }
            crate::updates::InstallState::Verification => {
                "Verifying checksum and executable format…".to_owned()
            }
            crate::updates::InstallState::RestartRequired => {
                "Verified and staged. Restart to finish installation.".to_owned()
            }
            crate::updates::InstallState::Failed(message) => format!("Update failed: {message}"),
            crate::updates::InstallState::Cancelled => {
                "Download cancelled; current app is unchanged.".to_owned()
            }
        };
        lines.push(Line::from(Span::styled(status, Style::default().fg(AMBER))));
    }
    lines.push(Line::from(format!(
        "Last check: {}{}",
        last_checked,
        if app.update_check_pending {
            " · checking in background…"
        } else {
            ""
        }
    )));
    lines.push(Line::from(match app.update_install_state.as_ref() {
        Some(crate::updates::InstallState::RestartRequired) => {
            "[r] Restart to finish · [x] Skip this version"
        }
        Some(
            crate::updates::InstallState::Downloading | crate::updates::InstallState::Verification,
        ) => "[Esc] Cancel before install · [x] Skip this version",
        Some(crate::updates::InstallState::Failed(_))
        | Some(crate::updates::InstallState::Cancelled) => {
            "[Enter] Retry · [x] Skip version · [Esc] Close"
        }
        _ if app.update_available.is_some() && can_self_update => {
            "[Enter] Confirm download · [x] Skip version · [Esc] Later"
        }
        _ if app.update_available.is_some() => {
            "Update using the original method · [x] Skip version"
        }
        _ => "[Esc] Close",
    }));
    if let Some(error) = &app.preferences.update_last_error {
        lines.push(Line::from(Span::styled(
            format!("Check error: {error}"),
            Style::default().fg(RED),
        )));
    }
    if let Some(available) = &app.update_available {
        let commit = available
            .commit
            .as_deref()
            .map(|value| format!(" · commit {}", &value[..value.len().min(12)]))
            .unwrap_or_default();
        lines.push(Line::from(Span::styled(
            format!(
                "Update available: {} · {}{commit}",
                available.version,
                available.channel.label()
            ),
            Style::default().fg(AMBER).add_modifier(Modifier::BOLD),
        )));
    } else if app.preferences.skipped_update_channel == Some(app.preferences.update_channel)
        && let Some(version) = app.preferences.skipped_update_version.as_deref()
    {
        lines.push(Line::from(Span::styled(
            format!("Skipped version: {version} · only this release is suppressed."),
            Style::default().fg(MUTED),
        )));
    } else if !app.update_check_pending && app.preferences.update_last_checked.is_some() {
        lines.push(Line::from(Span::styled(
            "No newer release found on the selected channel.",
            Style::default().fg(MUTED),
        )));
    }
    if let Some(available) = &app.update_available {
        lines.push(Line::from(
            "Source and package-manager installs use their normal update method.",
        ));
        if let Some(notes) = available
            .notes
            .as_deref()
            .filter(|notes| !notes.trim().is_empty())
        {
            lines.push(Line::from(Span::styled(
                "What's New",
                Style::default().fg(FIELD),
            )));
            lines.extend(
                notes
                    .lines()
                    .take(5)
                    .map(|note| Line::from(format!("• {}", note.trim().trim_start_matches("- ")))),
            );
        }
    }
    lines.extend([
        Line::from(""),
        Line::from("[c] Channel · [m] Mode · [s] Startup checks · [u] Check now"),
        Line::from("Rolling builds are never installed automatically."),
    ]);

    frame.render_widget(
        Paragraph::new(Text::from(lines))
            .block(panel("VERSION & RELEASE DISCOVERY"))
            .wrap(Wrap { trim: true }),
        popup,
    );
}

fn render_settings(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let popup = centered_rect(96, 92, area);
    frame.render_widget(Clear, popup);
    let matches = app.settings_matches();
    let setting_names = [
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
    let values = [
        format!("{} · cache {}", app.data_source, app.freshness.label()),
        format!(
            "{} · {}",
            app.preferences.update_channel.label(),
            app.preferences.update_mode.label()
        ),
        app.competition_filter
            .and_then(|id| app.competitions.iter().find(|item| item.id == id))
            .map(|item| item.name.clone())
            .unwrap_or_else(|| "All competitions".to_owned()),
        app.current_date.to_string(),
        app.match_filter.label().to_owned(),
        app.team_filter
            .and_then(|id| {
                app.fixtures.iter().find_map(|fixture| {
                    if fixture.home.id == id {
                        Some(fixture.home.name.clone())
                    } else if fixture.away.id == id {
                        Some(fixture.away.name.clone())
                    } else {
                        None
                    }
                })
            })
            .unwrap_or_else(|| "All teams".to_owned()),
        format!("{:?}", app.preferences.timezone),
        if app.preferences.compact_display {
            "Compact"
        } else {
            "Comfortable"
        }
        .to_owned(),
        "Clear competition/team/status/live/followed/search filters".to_owned(),
        if app.preferences.setup_dismissed {
            "Complete"
        } else {
            "Review setup checklist"
        }
        .to_owned(),
    ];
    let active = matches.get(app.settings_index).copied();
    let provider_setup = format!(
        "Provider: {}\nFOOTBALL_DATA_TOKEN: {}\nAPI_FOOTBALL_KEY: {}\nCache: {}\n\nKeys are read from your environment and never shown or stored here. Run sportui --diagnose only when you choose; it may use provider quota.",
        app.data_source,
        if std::env::var_os("FOOTBALL_DATA_TOKEN").is_some() {
            "configured"
        } else {
            "not configured"
        },
        if std::env::var_os("API_FOOTBALL_KEY").is_some() {
            "configured"
        } else {
            "not configured"
        },
        app.freshness.label()
    );
    let description = match active {
        Some(0) => provider_setup,
        Some(1) => format!(
            "Installed {} · {} · {}\nSelected channel: {}. Updates are offered only for installer-managed release binaries.",
            crate::updates::current_version(),
            crate::updates::current_channel(),
            crate::updates::current_target(),
            app.preferences.update_channel.label()
        ),
        Some(2) => "Choose a competition from the provider catalog. This selection is saved as the next launch default.".to_owned(),
        Some(3) => "The selected fixture date is saved. Enter resets to today; use [ and ] on the match list to change the date.".to_owned(),
        Some(4) => "Cycle All, Live, Scheduled, Finished, and Other. The current status filter is saved between launches.".to_owned(),
        Some(5) => "Cycle the team filter from the teams available in this fixture set. The selection is saved.".to_owned(),
        Some(6) => "Choose local or UTC kickoff display. UTC date selection remains unchanged.".to_owned(),
        Some(7) => "Compact reduces the match view for small terminals; Comfortable uses the full layout when space allows.".to_owned(),
        Some(8) => "Reset competition, team, status, live-only, followed-only, and search filters; keep favorites and reminders.".to_owned(),
        Some(9) => "Provider selection, credentials, cache freshness, global-live setup, and help are available here. Secrets remain outside SportUI.".to_owned(),
        _ => "No settings match this search. Clear the query with Backspace.".to_owned(),
    };

    let inner = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(0),
            Constraint::Length(2),
        ])
        .split(popup);
    frame.render_widget(
        Paragraph::new(format!("Search settings: {}", app.settings_query))
            .block(panel("SETTINGS · type to search · Esc close")),
        inner[0],
    );
    if popup.width >= 70 {
        let columns = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(45), Constraint::Percentage(55)])
            .split(inner[1]);
        let items = matches
            .iter()
            .map(|index| ListItem::new(format!("{} · {}", setting_names[*index], values[*index])))
            .collect::<Vec<_>>();
        let mut state = ListState::default();
        if !matches.is_empty() {
            state.select(Some(app.settings_index));
        }
        frame.render_stateful_widget(
            List::new(items)
                .highlight_style(Style::default().fg(GREEN).add_modifier(Modifier::BOLD))
                .highlight_symbol("› ")
                .block(panel("MATCHDAY PREFERENCES")),
            columns[0],
            &mut state,
        );
        frame.render_widget(
            Paragraph::new(description)
                .wrap(Wrap { trim: true })
                .block(panel("INSPECTOR")),
            columns[1],
        );
    } else {
        let selected = active
            .map(|index| format!("{}: {}", setting_names[index], values[index]))
            .unwrap_or_else(|| "No matching settings".to_owned());
        frame.render_widget(
            Paragraph::new(format!("{selected}\n\n{description}"))
                .wrap(Wrap { trim: true })
                .block(panel("SETTINGS · ↑↓ select · Enter change")),
            inner[1],
        );
    }
    frame.render_widget(
        Paragraph::new(
            "Enter change · ↑/↓ navigate · Reset filters is a setting · U updates · ? help",
        ),
        inner[2],
    );
}

fn render_welcome(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let popup = centered_rect(84, 74, area);
    frame.render_widget(Clear, popup);
    let notes = app
        .preferences
        .latest_release_notes
        .as_deref()
        .unwrap_or("SportUI was updated. Release notes are not available.");
    frame.render_widget(
        Paragraph::new(Text::from(vec![
            Line::from(Span::styled(
                "SPORTUI · WHAT'S NEW",
                Style::default().fg(GREEN).add_modifier(Modifier::BOLD),
            )),
            Line::from(""),
            Line::from(notes),
            Line::from(""),
            Line::from("Press any key to continue. Press W later to review these notes."),
        ]))
        .wrap(Wrap { trim: true })
        .block(panel("POST-UPDATE WELCOME")),
        popup,
    );
}

fn render_first_run(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let popup = centered_rect(88, 88, area);
    frame.render_widget(Clear, popup);
    let football_data = std::env::var_os("FOOTBALL_DATA_TOKEN").is_some();
    let live_key = std::env::var_os("API_FOOTBALL_KEY").is_some();
    let text = Text::from(vec![
        Line::from(Span::styled(
            "FIRST-RUN CHECKLIST",
            Style::default().fg(GREEN).add_modifier(Modifier::BOLD),
        )),
        Line::from("Credentials are never shown or stored."),
        Line::from(format!("Schedule provider: {}", app.data_source)),
        Line::from(format!(
            "Provider credentials: {}",
            if football_data {
                "football-data.org token configured"
            } else {
                "OpenLigaDB works without a token"
            }
        )),
        Line::from(format!("Fixture cache: {}", app.freshness.label())),
        Line::from(format!(
            "Account-wide live feed: {}",
            if live_key {
                "API-Football key configured"
            } else {
                "optional; set API_FOOTBALL_KEY to enable"
            }
        )),
        Line::from("?: Help · S: Settings · --diagnose: on demand"),
        Line::from("Any key continues."),
    ]);
    frame.render_widget(
        Paragraph::new(text)
            .wrap(Wrap { trim: true })
            .block(panel("WELCOME TO SPORTUI")),
        popup,
    );
}

fn render_competitions(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let popup = centered_rect(76, 78, area);
    frame.render_widget(Clear, popup);
    if app.competitions.is_empty() {
        let message = if app.competition_catalog_loading {
            "Loading provider competition catalog…"
        } else if let Some(error) = &app.competition_catalog_error {
            error
        } else {
            "Provider returned no available competitions."
        };
        frame.render_widget(
            Paragraph::new(message)
                .style(Style::default().fg(MUTED))
                .wrap(Wrap { trim: true })
                .block(
                    Block::default()
                        .title(" LEAGUES · ESC CLOSE ")
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(GREEN)),
                ),
            popup,
        );
        return;
    }
    let default_option = if app.data_source.starts_with("OpenLigaDB") {
        "Configured default league"
    } else {
        "All competitions"
    };
    let options = std::iter::once(default_option.to_owned())
        .chain(app.competitions.iter().map(|competition| {
            if competition.country == "Unknown" {
                format!(
                    "{} ({})",
                    competition.name,
                    competition.code.as_deref().unwrap_or("—")
                )
            } else {
                format!(
                    "{} · {} ({})",
                    competition.name,
                    competition.country,
                    competition.code.as_deref().unwrap_or("—")
                )
            }
        }))
        .map(ListItem::new)
        .collect::<Vec<_>>();
    let mut state = ListState::default();
    state.select(Some(app.competition_picker_index));
    frame.render_stateful_widget(
        List::new(options)
            .highlight_style(Style::default().fg(GREEN).add_modifier(Modifier::BOLD))
            .highlight_symbol("› ")
            .block(
                Block::default()
                    .title(" LEAGUES · ↑↓ SELECT · ENTER APPLY · ESC CANCEL ")
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(GREEN)),
            ),
        popup,
        &mut state,
    );
}

fn render_search(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let popup = centered_rect(72, 24, area);
    frame.render_widget(Clear, popup);
    frame.render_widget(
        Paragraph::new(vec![
            Line::from(Span::styled(
                "Search fixtures",
                Style::default().fg(GREEN).add_modifier(Modifier::BOLD),
            )),
            Line::from(vec![
                Span::styled("> ", Style::default().fg(FIELD)),
                Span::raw(app.search_input.clone()),
                Span::styled("▏", Style::default().fg(GREEN)),
            ]),
            Line::from(Span::styled(
                "Enter apply · Esc cancel · Backspace delete",
                Style::default().fg(MUTED),
            )),
        ])
        .block(
            Block::default()
                .title(" SEARCH ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(GREEN)),
        ),
        popup,
    );
}

fn render_reminder(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let popup = centered_rect(64, 30, area);
    frame.render_widget(Clear, popup);
    frame.render_widget(
        Paragraph::new(vec![
            Line::from(Span::styled(
                "KICKOFF REMINDER",
                Style::default().fg(GREEN).add_modifier(Modifier::BOLD),
            )),
            Line::from(
                app.reminder_alert
                    .as_deref()
                    .unwrap_or("A scheduled match is starting."),
            ),
            Line::from(Span::styled(
                "Press any key to dismiss",
                Style::default().fg(MUTED),
            )),
        ])
        .alignment(Alignment::Center)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(GREEN)),
        )
        .wrap(Wrap { trim: true }),
        popup,
    );
}

fn panel(title: impl Into<String>) -> Block<'static> {
    Block::default()
        .title(Span::styled(
            format!(" {} ", title.into()),
            Style::default().fg(FIELD).add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(BORDER))
}

fn centered_rect(percent_x: u16, percent_y: u16, area: Rect) -> Rect {
    if area.width == 0 || area.height == 0 {
        return area;
    }
    let width = (area.width * percent_x / 100).clamp(1, area.width);
    let height = (area.height * percent_y / 100).clamp(1, area.height);
    Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    fn render_text(app: &App) -> String {
        render_at(app, 120, 40)
    }

    fn render_at(app: &App, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("test terminal");
        terminal
            .draw(|frame| render(frame, app))
            .expect("render UI");
        terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect()
    }

    #[test]
    fn empty_matchday_panels_explain_filters_and_live_feed_setup() {
        let mut app = App::default();
        app.fixtures.iter_mut().for_each(|fixture| {
            fixture.status = MatchStatus::Scheduled;
        });
        app.freshness = DataFreshness::Fresh;
        app.match_filter = crate::app::MatchFilter::Finished;

        let text = render_text(&app);
        assert!(text.contains("Finished"));
        assert!(text.contains("Reset filters"));
        assert!(text.contains("Set API_FOOTBALL_KEY"));
    }

    #[test]
    fn watch_options_disclose_unverified_match_and_access_availability() {
        let mut app = App::default();
        app.overlay = Some(Overlay::WatchOptions);

        let text = render_text(&app);
        assert!(text.contains("UEFA.tv"));
        assert!(text.contains("OneFootball"));
        assert!(text.contains("Access unknown"));
        assert!(text.contains("No territories verified"));
        assert!(text.contains("Region not selected"));
        assert!(text.contains("No match-specific stream is played by SportUI"));
    }

    #[test]
    fn searchable_settings_and_update_dialogs_render_in_small_terminals() {
        let mut settings = App::default();
        settings.overlay = Some(Overlay::Settings);
        let text = render_at(&settings, 32, 10);
        assert!(text.contains("SETTINGS"));

        let mut updates = App::default();
        updates.overlay = Some(Overlay::Updates);
        updates.update_available = Some(crate::updates::AvailableUpdate {
            version: "0.2.0".to_owned(),
            channel: crate::storage::UpdateChannel::Stable,
            commit: None,
            notes: Some("Short release note".to_owned()),
        });
        updates.update_install_state = Some(crate::updates::InstallState::RestartRequired);
        let text = render_at(&updates, 40, 12);
        assert!(text.contains("Verified"));

        let mut first_run = App::default();
        first_run.overlay = Some(Overlay::FirstRun);
        let text = render_at(&first_run, 48, 14);
        assert!(text.contains("FIRST-RUN CHECKLIST"));
        assert!(text.contains("Credentials are never shown"));
    }

    #[test]
    fn settings_inspector_redacts_provider_secret_values() {
        let mut app = App::default();
        app.overlay = Some(Overlay::Settings);
        app.settings_query = "provider".to_owned();
        let text = render_text(&app);
        assert!(text.contains("not configured") || text.contains("configured"));
        assert!(!text.contains("your-token"));
        assert!(text.contains("never shown"));
    }

    #[test]
    fn fixture_rows_show_full_team_names() {
        let app = App::default();
        let fixtures = app.visible_fixtures();
        let widths = team_name_widths(&fixtures);
        let lines: Vec<String> = fixtures
            .iter()
            .take(2)
            .enumerate()
            .map(|(index, fixture)| {
                fixture_line(&app, fixture, index == 0, widths)
                    .spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect()
            })
            .collect();

        for (line, fixture) in lines.iter().zip(fixtures.iter().take(2)) {
            assert!(line.contains(&fixture.home.name));
            assert!(line.contains(&fixture.away.name));
        }
        assert_eq!(
            lines[0].chars().position(|ch| ch == '│'),
            lines[1].chars().position(|ch| ch == '│'),
            "fixture metadata columns stay aligned"
        );
    }

    #[test]
    fn narrow_fixture_text_wraps_without_dropping_team_names() {
        let text = "Manchester United - Real Sociedad";
        let lines = wrap_text(text, 12);

        assert!(lines.iter().all(|line| line.chars().count() <= 12));
        assert!(lines.join(" ").contains(text));
    }
}
