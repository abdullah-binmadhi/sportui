use std::{collections::HashMap, env};

use anyhow::{Context, Result, anyhow};
use reqwest::Url;

use crate::domain::Fixture;

const STREAM_URL_PREFIX: &str = "SPORTUI_STREAM_URL_";

pub trait StreamProvider {
    fn resolve(&self, fixture: &Fixture) -> StreamResolution<'_>;
}

#[derive(Clone, Copy, Debug)]
pub enum StreamResolution<'a> {
    Available { page: &'a Url },
    Unavailable,
}

impl<'a> StreamResolution<'a> {
    pub fn page(self) -> Option<&'a Url> {
        match self {
            Self::Available { page } => Some(page),
            Self::Unavailable => None,
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            Self::Available { .. } => {
                "Provider page configured · commentary selection stays in its player"
            }
            Self::Unavailable => "No viewing provider configured · score-only mode",
        }
    }
}

#[derive(Default)]
pub struct EnvironmentStreamProvider {
    links: HashMap<u32, Url>,
}

impl EnvironmentStreamProvider {
    pub fn from_env() -> Result<Self> {
        let mut links = HashMap::new();
        for (key, value) in env::vars_os() {
            let Some(key) = key.to_str() else {
                continue;
            };
            let Some(fixture_id) = key.strip_prefix(STREAM_URL_PREFIX) else {
                continue;
            };
            let fixture_id = fixture_id
                .parse::<u32>()
                .with_context(|| format!("invalid fixture ID in {key}"))?;
            let value = value
                .into_string()
                .map_err(|_| anyhow!("{key} must contain a valid Unicode URL"))?;
            links.insert(
                fixture_id,
                parse_official_page(&value).with_context(|| key.to_owned())?,
            );
        }
        Ok(Self { links })
    }

    pub fn configured_count(&self) -> usize {
        self.links.len()
    }
}

impl StreamProvider for EnvironmentStreamProvider {
    fn resolve(&self, fixture: &Fixture) -> StreamResolution<'_> {
        match self.links.get(&fixture.id) {
            Some(page) => StreamResolution::Available { page },
            None => StreamResolution::Unavailable,
        }
    }
}

fn parse_official_page(value: &str) -> Result<Url> {
    let url = Url::parse(value).map_err(|_| anyhow!("expected an absolute HTTP(S) URL"))?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        anyhow::bail!("stream page must be HTTP(S), have a host, and contain no credentials");
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_http_and_https_pages_without_embedded_credentials() {
        assert!(parse_official_page("https://broadcaster.example/match").is_ok());
        assert!(parse_official_page("http://broadcaster.example/match").is_ok());
        let error = parse_official_page("https://user:private-marker@broadcaster.example/match")
            .expect_err("embedded credentials must be rejected");
        assert!(!format!("{error:#}").contains("private-marker"));
        assert!(parse_official_page("file:///tmp/match").is_err());
        assert!(parse_official_page("javascript:alert(1)").is_err());
        assert!(parse_official_page("/relative/match").is_err());
    }

    #[test]
    fn configured_page_is_resolved_for_its_fixture_only() {
        let fixtures = crate::mock::fixtures();
        let provider = EnvironmentStreamProvider {
            links: HashMap::from([(
                fixtures[0].id,
                parse_official_page("https://broadcaster.example/match").unwrap(),
            )]),
        };

        assert_eq!(
            provider.resolve(&fixtures[0]).page().map(Url::as_str),
            Some("https://broadcaster.example/match")
        );
        assert!(provider.resolve(&fixtures[1]).page().is_none());
    }
}
