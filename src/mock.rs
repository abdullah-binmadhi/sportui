use chrono::{NaiveDate, NaiveTime};

use crate::domain::{
    Competition, Fixture, LineupPlayer, MatchEvent, MatchEventKind, MatchStatistic, MatchStatus,
    Score, Team, today_utc,
};

pub fn fixtures() -> Vec<Fixture> {
    fixtures_on(today_utc())
}

pub fn fixtures_on(today: NaiveDate) -> Vec<Fixture> {
    vec![
        Fixture {
            id: 1,
            competition: competition(PL, "PL", "Premier League", "England"),
            home: team(64, "Liverpool", "LIV"),
            away: team(65, "Manchester City", "MCI"),
            score: Score {
                home: Some(2),
                away: Some(1),
            },
            status: MatchStatus::Live { minute: Some(67) },
            utc_date: today
                .and_time(NaiveTime::from_hms_opt(16, 30, 0).expect("valid mock time"))
                .and_utc()
                .to_rfc3339(),
            events: vec![
                event(12, MatchEventKind::Goal, "LIV", "Salah"),
                event(38, MatchEventKind::YellowCard, "MCI", "Rodri"),
                event(51, MatchEventKind::Goal, "LIV", "Salah"),
                event(62, MatchEventKind::Goal, "MCI", "Haaland"),
                event(65, MatchEventKind::Substitution, "LIV", "Nunez for Diaz"),
            ],
            home_lineup: vec![
                LineupPlayer {
                    name: "Alisson".into(),
                    position: Some("Goalkeeper".into()),
                    shirt_number: Some(1),
                    is_substitute: false,
                },
                LineupPlayer {
                    name: "Virgil van Dijk".into(),
                    position: Some("Centre-Back".into()),
                    shirt_number: Some(4),
                    is_substitute: false,
                },
            ],
            away_lineup: vec![],
            statistics: vec![
                statistic("Possession", "54%", "46%"),
                statistic("Shots", "12", "8"),
                statistic("On target", "5", "4"),
                statistic("Corners", "6", "3"),
            ],
        },
        Fixture {
            id: 2,
            competition: competition(PL, "PL", "Premier League", "England"),
            home: team(57, "Arsenal", "ARS"),
            away: team(61, "Chelsea", "CHE"),
            score: Score {
                home: Some(0),
                away: Some(0),
            },
            status: MatchStatus::HalfTime,
            utc_date: today
                .and_time(NaiveTime::from_hms_opt(14, 0, 0).expect("valid mock time"))
                .and_utc()
                .to_rfc3339(),
            events: vec![],
            home_lineup: vec![],
            away_lineup: vec![],
            statistics: vec![],
        },
        Fixture {
            id: 3,
            competition: competition(PL, "PL", "Premier League", "England"),
            home: team(67, "Newcastle United", "NEW"),
            away: team(73, "Tottenham Hotspur", "TOT"),
            score: Score {
                home: None,
                away: None,
            },
            status: MatchStatus::Scheduled,
            utc_date: today
                .and_time(NaiveTime::from_hms_opt(18, 30, 0).expect("valid mock time"))
                .and_utc()
                .to_rfc3339(),
            events: vec![],
            home_lineup: vec![],
            away_lineup: vec![],
            statistics: vec![],
        },
        Fixture {
            id: 4,
            competition: competition(2014, "PD", "La Liga", "Spain"),
            home: team(86, "Real Madrid", "RMA"),
            away: team(78, "Atletico Madrid", "ATM"),
            score: Score {
                home: None,
                away: None,
            },
            status: MatchStatus::Scheduled,
            utc_date: today
                .and_time(NaiveTime::from_hms_opt(21, 0, 0).expect("valid mock time"))
                .and_utc()
                .to_rfc3339(),
            events: vec![],
            home_lineup: vec![],
            away_lineup: vec![],
            statistics: vec![],
        },
        Fixture {
            id: 5,
            competition: competition(2019, "SA", "Serie A", "Italy"),
            home: team(98, "AC Milan", "MIL"),
            away: team(108, "Inter", "INT"),
            score: Score {
                home: None,
                away: None,
            },
            status: MatchStatus::Scheduled,
            utc_date: today
                .and_time(NaiveTime::from_hms_opt(20, 0, 0).expect("valid mock time"))
                .and_utc()
                .to_rfc3339(),
            events: vec![],
            home_lineup: vec![],
            away_lineup: vec![],
            statistics: vec![],
        },
        Fixture {
            id: 6,
            competition: competition(2014, "PD", "La Liga", "Spain"),
            home: team(81, "Barcelona", "BAR"),
            away: team(92, "Real Sociedad", "RSO"),
            score: Score {
                home: Some(2),
                away: Some(1),
            },
            status: MatchStatus::FullTime,
            utc_date: today
                .and_time(NaiveTime::from_hms_opt(12, 0, 0).expect("valid mock time"))
                .and_utc()
                .to_rfc3339(),
            events: vec![],
            home_lineup: vec![],
            away_lineup: vec![],
            statistics: vec![],
        },
    ]
}

fn competition(id: u32, code: &str, name: &str, country: &str) -> Competition {
    Competition {
        id,
        code: Some(code.to_owned()),
        name: name.to_owned(),
        country: country.to_owned(),
    }
}

fn team(id: u32, name: &str, code: &str) -> Team {
    Team {
        id,
        name: name.to_owned(),
        code: code.to_owned(),
    }
}

fn event(minute: u16, kind: MatchEventKind, team_code: &str, description: &str) -> MatchEvent {
    MatchEvent {
        minute: format!("{minute}'"),
        kind,
        team_code: team_code.to_owned(),
        description: description.to_owned(),
    }
}

fn statistic(name: &str, home: &str, away: &str) -> MatchStatistic {
    MatchStatistic {
        name: name.to_owned(),
        home: home.to_owned(),
        away: away.to_owned(),
    }
}

const PL: u32 = 2021;
