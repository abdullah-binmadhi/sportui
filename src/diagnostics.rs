use std::{env, ffi::OsStr, path::Path};

use anyhow::Result;

use crate::{
    playback::browser_command,
    providers::{DataProvider, api_football::ApiFootballClient, stream::EnvironmentStreamProvider},
};

pub async fn run() -> Result<()> {
    println!("SportUI diagnostics");
    println!("Credentials and configured URLs are never printed.");

    match DataProvider::from_env() {
        Ok(Some(provider)) => {
            println!("Data provider: {}", provider.source_label());
            println!("Provider check: {}", provider.diagnose().await);
        }
        Ok(None) => {
            println!("Data provider: demo fixtures (SPORTUI_DATA_PROVIDER=demo)");
        }
        Err(_) => {
            println!("Data provider: invalid configuration (values hidden)");
            if env::var_os("FOOTBALL_DATA_TOKEN").is_some() {
                println!("football-data.org token: configured (value hidden)");
            }
        }
    }

    match ApiFootballClient::from_env() {
        Ok(Some(provider)) => match provider.live_fixtures().await {
            Ok(fixtures) => {
                let confirmed_live = fixtures.iter().filter(|fixture| fixture.is_live()).count();
                let half_time = fixtures
                    .iter()
                    .filter(|fixture| {
                        matches!(fixture.status, crate::domain::MatchStatus::HalfTime)
                    })
                    .count();
                println!(
                    "API-Football live feed: endpoint available; {} confirmed ({} in-play, {} half-time), {} returned; freshness checked now; account coverage not verified",
                    confirmed_live,
                    confirmed_live.saturating_sub(half_time),
                    half_time,
                    fixtures.len()
                );
            }
            Err(error) => println!("API-Football live feed: unavailable ({error:#})"),
        },
        Ok(None) => println!("API-Football live feed: not configured (set API_FOOTBALL_KEY)"),
        Err(_) => println!("API-Football live feed: invalid configuration (value hidden)"),
    }

    match EnvironmentStreamProvider::from_env() {
        Ok(provider) => println!(
            "Optional provider pages: configuration valid ({} configured)",
            provider.configured_count()
        ),
        Err(_) => println!(
            "Optional provider pages: invalid configuration (URL values hidden; check SPORTUI_STREAM_URL_<fixture-id>)"
        ),
    }

    println!(
        "System browser launcher: {}",
        browser_command().map(availability).unwrap_or("unsupported")
    );
    println!("mpv (optional; diagnostic only): {}", availability("mpv"));
    Ok(())
}

fn availability(command: &str) -> &'static str {
    if find_executable(command, env::var_os("PATH").as_deref()) {
        "available"
    } else {
        "not found on PATH"
    }
}

fn find_executable(command: &str, path: Option<&OsStr>) -> bool {
    let Some(path) = path else {
        return false;
    };
    let names = executable_names(command);
    env::split_paths(path).any(|directory| {
        names
            .iter()
            .any(|name| executable_candidate(&directory.join(name)))
    })
}

#[cfg(windows)]
fn executable_names(command: &str) -> Vec<String> {
    let path = Path::new(command);
    if path.extension().is_some() {
        return vec![command.to_owned()];
    }
    let extensions = env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_owned());
    std::iter::once(command.to_owned())
        .chain(
            extensions
                .split(';')
                .map(|extension| format!("{command}{extension}")),
        )
        .collect()
}

#[cfg(not(windows))]
fn executable_names(command: &str) -> Vec<String> {
    vec![command.to_owned()]
}

fn executable_candidate(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).is_ok_and(|metadata| metadata.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn executable_detection_requires_a_file_in_path() {
        let directory = tempfile::tempdir().expect("temporary PATH");
        let binary = directory.path().join("mpv");
        std::fs::write(&binary, "binary").expect("write fixture");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755))
                .expect("mark executable");
        }

        assert!(find_executable("mpv", Some(directory.path().as_os_str())));
        assert!(!find_executable(
            "missing",
            Some(directory.path().as_os_str())
        ));
        assert!(!find_executable("mpv", None));
    }
}
