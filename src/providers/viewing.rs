use anyhow::{Context, Result, anyhow};
use chrono::{DateTime, Days, NaiveDate, Utc};
use reqwest::Url;

use crate::domain::Fixture;

const MAX_AVAILABILITY_AGE_DAYS: i64 = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum AccessModel {
    Free,
    FreeAccount,
    Subscription,
    PayPerView,
    Unknown,
}

impl AccessModel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Free => "Free",
            Self::FreeAccount => "Free account",
            Self::Subscription => "Subscription",
            Self::PayPerView => "Pay-per-view",
            Self::Unknown => "Access unknown",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum EventAvailability {
    ConfirmedEvent,
    ProviderPage,
    Unknown,
}

impl EventAvailability {
    pub fn label(self) -> &'static str {
        match self {
            Self::ConfirmedEvent => "Confirmed event",
            Self::ProviderPage => "Provider page",
            Self::Unknown => "Availability unknown",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum PlaybackMode {
    BrowserOnly,
    AuthorizedMpv,
    NotVerified,
}

#[derive(Clone, Copy, Debug)]
pub struct OfficialProvider {
    pub id: &'static str,
    pub display_name: &'static str,
    pub official_domain: &'static str,
    pub territories: &'static [&'static str],
    pub competitions: &'static [&'static str],
    pub access_model: AccessModel,
    pub account_required: Option<bool>,
    pub official_page_url: &'static str,
    pub match_url_template: Option<&'static str>,
    pub match_url_evidence_url: Option<&'static str>,
    pub event_availability: EventAvailability,
    pub playback_mode: PlaybackMode,
    pub direct_play_evidence_url: Option<&'static str>,
    pub last_verified_at: &'static str,
    pub review_expires_at: &'static str,
    pub evidence_url: &'static str,
    pub terms_url: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchIdentity {
    competition: String,
    home: String,
    away: String,
    kickoff_utc: DateTime<Utc>,
}

impl MatchIdentity {
    pub fn from_fixture(fixture: &Fixture) -> Option<Self> {
        let kickoff_utc = DateTime::parse_from_rfc3339(&fixture.utc_date)
            .ok()?
            .with_timezone(&Utc);
        Some(Self {
            competition: normalize_name(&fixture.competition.name),
            home: normalize_name(&fixture.home.name),
            away: normalize_name(&fixture.away.name),
            kickoff_utc,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AvailabilityListing {
    pub provider_id: String,
    pub match_identity: MatchIdentity,
    pub territory: String,
    pub availability: EventAvailability,
    pub access_model: AccessModel,
    pub account_required: Option<bool>,
    pub event_page_url: String,
    pub evidence_url: String,
    pub terms_url: Option<String>,
    pub verified_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AvailabilityStatus<'a> {
    RegionNotSelected,
    NoListing,
    RegionMismatch(&'a AvailabilityListing),
    Stale(&'a AvailabilityListing),
    ProviderPage(&'a AvailabilityListing),
    ConfirmedEvent(&'a AvailabilityListing),
}

impl<'a> AvailabilityStatus<'a> {
    pub fn label(self) -> &'static str {
        match self {
            Self::RegionNotSelected => "Region not selected",
            Self::NoListing => "No verified event listing",
            Self::RegionMismatch(_) => "Listing is for another territory",
            Self::Stale(_) => "Listing is stale",
            Self::ProviderPage(_) => "Provider page only",
            Self::ConfirmedEvent(_) => "Confirmed event page",
        }
    }

    pub fn listing(self) -> Option<&'a AvailabilityListing> {
        match self {
            Self::RegionMismatch(listing)
            | Self::Stale(listing)
            | Self::ProviderPage(listing)
            | Self::ConfirmedEvent(listing) => Some(listing),
            Self::RegionNotSelected | Self::NoListing => None,
        }
    }
}

impl OfficialProvider {
    pub fn page_url(&self) -> Result<Url> {
        validate_official_url(self.official_page_url, self.official_domain)
    }
}

const PROVIDERS: &[OfficialProvider] = &[
    OfficialProvider {
        id: "uefa-tv",
        display_name: "UEFA.tv",
        official_domain: "uefa.tv",
        territories: &[],
        competitions: &[],
        access_model: AccessModel::Unknown,
        account_required: None,
        official_page_url: "https://www.uefa.tv/",
        match_url_template: None,
        match_url_evidence_url: None,
        event_availability: EventAvailability::ProviderPage,
        playback_mode: PlaybackMode::BrowserOnly,
        direct_play_evidence_url: None,
        last_verified_at: "2026-12-12",
        review_expires_at: "2027-01-11",
        evidence_url: "https://www.uefa.tv/",
        terms_url: None,
    },
    OfficialProvider {
        id: "onefootball",
        display_name: "OneFootball",
        official_domain: "onefootball.com",
        territories: &[],
        competitions: &[],
        access_model: AccessModel::Unknown,
        account_required: None,
        official_page_url: "https://onefootball.com/en/home",
        match_url_template: None,
        match_url_evidence_url: None,
        event_availability: EventAvailability::ProviderPage,
        playback_mode: PlaybackMode::BrowserOnly,
        direct_play_evidence_url: None,
        last_verified_at: "2026-12-12",
        review_expires_at: "2027-01-11",
        evidence_url: "https://onefootball.com/en/home",
        terms_url: None,
    },
];

pub fn catalog() -> &'static [OfficialProvider] {
    PROVIDERS
}

pub fn availability_records() -> &'static [AvailabilityListing] {
    &[]
}

pub fn provider_page_review_expired(provider: &OfficialProvider, today: NaiveDate) -> bool {
    NaiveDate::parse_from_str(provider.review_expires_at, "%Y-%m-%d")
        .map_or(true, |expiry| today > expiry)
}

pub fn resolve_availability<'a>(
    listings: &'a [AvailabilityListing],
    provider_id: &str,
    fixture: &Fixture,
    territory: Option<&str>,
    now: DateTime<Utc>,
) -> AvailabilityStatus<'a> {
    let Some(territory) = territory else {
        return AvailabilityStatus::RegionNotSelected;
    };
    let Some(match_identity) = MatchIdentity::from_fixture(fixture) else {
        return AvailabilityStatus::NoListing;
    };
    let matching = listings.iter().filter(|listing| {
        listing.provider_id == provider_id && listing.match_identity == match_identity
    });
    let Some(listing) = matching
        .clone()
        .filter(|listing| listing.territory == territory)
        .max_by_key(|listing| listing.verified_at)
    else {
        let Some(listing) = matching.max_by_key(|listing| listing.verified_at) else {
            return AvailabilityStatus::NoListing;
        };
        return AvailabilityStatus::RegionMismatch(listing);
    };
    if listing.expires_at <= now {
        return AvailabilityStatus::Stale(listing);
    }
    match listing.availability {
        EventAvailability::ProviderPage => AvailabilityStatus::ProviderPage(listing),
        EventAvailability::ConfirmedEvent => AvailabilityStatus::ConfirmedEvent(listing),
        EventAvailability::Unknown => AvailabilityStatus::NoListing,
    }
}

pub fn validate_catalog() -> Result<()> {
    for provider in PROVIDERS {
        validate_provider(provider)
            .with_context(|| format!("validating official viewing provider {}", provider.id))?;
    }
    for listing in availability_records() {
        let provider = PROVIDERS
            .iter()
            .find(|provider| provider.id == listing.provider_id)
            .ok_or_else(|| anyhow!("availability listing references an unknown provider"))?;
        validate_listing(listing, provider).with_context(|| {
            format!(
                "validating availability listing for {}",
                listing.provider_id
            )
        })?;
    }
    Ok(())
}

pub fn validate_listing(listing: &AvailabilityListing, provider: &OfficialProvider) -> Result<()> {
    if listing.provider_id != provider.id {
        anyhow::bail!("availability listing provider ID does not match its catalog entry");
    }
    if !is_country_code(&listing.territory) {
        anyhow::bail!("availability listing territory must be an uppercase two-letter code");
    }
    if !provider.territories.is_empty()
        && !provider.territories.contains(&listing.territory.as_str())
    {
        anyhow::bail!("availability listing territory is not declared by the provider");
    }
    if listing.match_identity.competition.is_empty()
        || listing.match_identity.home.is_empty()
        || listing.match_identity.away.is_empty()
    {
        anyhow::bail!("availability listing requires competition and team identity");
    }
    if listing.expires_at <= listing.verified_at {
        anyhow::bail!("availability listing expiry must be later than verification");
    }
    if listing.verified_at > Utc::now() {
        anyhow::bail!("availability listing verification timestamp cannot be in the future");
    }
    if listing.expires_at > listing.verified_at + chrono::Duration::days(MAX_AVAILABILITY_AGE_DAYS)
    {
        anyhow::bail!("availability listing must expire within 30 days");
    }
    if listing.availability == EventAvailability::Unknown {
        anyhow::bail!("unknown availability cannot be stored as a verified listing");
    }
    validate_official_url(&listing.event_page_url, provider.official_domain)?;
    validate_official_url(&listing.evidence_url, provider.official_domain)?;
    if let Some(terms_url) = &listing.terms_url {
        validate_official_url(terms_url, provider.official_domain)?;
    }
    if (listing.access_model != AccessModel::Unknown || listing.account_required.is_some())
        && listing.terms_url.is_none()
    {
        anyhow::bail!("access claims require an official terms URL");
    }
    Ok(())
}

fn validate_provider(provider: &OfficialProvider) -> Result<()> {
    if provider.id.is_empty() || provider.display_name.is_empty() {
        anyhow::bail!("provider ID and display name are required");
    }
    if provider.official_domain.is_empty()
        || provider.official_domain.contains('/')
        || provider.official_domain.contains(':')
    {
        anyhow::bail!("provider must declare a bare official domain");
    }
    if provider
        .territories
        .iter()
        .any(|territory| !is_country_code(territory))
    {
        anyhow::bail!("territories must use uppercase two-letter country codes");
    }
    let verified_at = NaiveDate::parse_from_str(provider.last_verified_at, "%Y-%m-%d")
        .context("last_verified_at must be an ISO 8601 date")?;
    let review_expires_at = NaiveDate::parse_from_str(provider.review_expires_at, "%Y-%m-%d")
        .context("review_expires_at must be an ISO 8601 date")?;
    if review_expires_at <= verified_at
        || review_expires_at
            > verified_at
                .checked_add_days(Days::new(MAX_AVAILABILITY_AGE_DAYS as u64))
                .ok_or_else(|| anyhow!("provider review expiry is out of range"))?
    {
        anyhow::bail!("provider page review must expire within 30 days");
    }
    validate_official_url(provider.official_page_url, provider.official_domain)?;
    validate_official_url(provider.evidence_url, provider.official_domain)?;
    if let Some(terms_url) = provider.terms_url {
        validate_official_url(terms_url, provider.official_domain)?;
    }
    if (provider.access_model != AccessModel::Unknown || provider.account_required.is_some())
        && provider.terms_url.is_none()
    {
        anyhow::bail!("access claims require an official terms URL");
    }
    match (provider.match_url_template, provider.match_url_evidence_url) {
        (Some(template), Some(evidence)) => {
            let without_match_id = template.replace("{match_id}", "");
            if !template.contains("{match_id}")
                || without_match_id.contains('{')
                || without_match_id.contains('}')
            {
                anyhow::bail!("match URL template must use only the documented {{match_id}} field");
            }
            validate_official_url(
                &template.replace("{match_id}", "sample"),
                provider.official_domain,
            )?;
            validate_official_url(evidence, provider.official_domain)?;
        }
        (None, None) => {}
        _ => anyhow::bail!("match URL templates require official documentation evidence"),
    }
    if provider.event_availability == EventAvailability::ConfirmedEvent {
        anyhow::bail!("the general provider catalog cannot claim a confirmed match event");
    }
    match (provider.playback_mode, provider.direct_play_evidence_url) {
        (PlaybackMode::AuthorizedMpv, Some(evidence)) => {
            validate_official_url(evidence, provider.official_domain)?;
        }
        (PlaybackMode::AuthorizedMpv, None) => {
            anyhow::bail!("authorized MPV requires official direct-play evidence");
        }
        (_, Some(evidence)) => {
            validate_official_url(evidence, provider.official_domain)?;
        }
        (_, None) => {}
    }
    Ok(())
}

fn normalize_name(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn is_country_code(value: &str) -> bool {
    value.len() == 2 && value.bytes().all(|byte| byte.is_ascii_uppercase())
}

fn validate_official_url(value: &str, official_domain: &str) -> Result<Url> {
    let url = Url::parse(value).map_err(|_| anyhow!("expected an absolute HTTPS URL"))?;
    let host = url
        .host_str()
        .ok_or_else(|| anyhow!("official URL must have a host"))?;
    let is_official_host = host == official_domain
        || host
            .strip_suffix(official_domain)
            .is_some_and(|prefix| prefix.ends_with('.'));
    if url.scheme() != "https"
        || !is_official_host
        || !url.username().is_empty()
        || url.password().is_some()
    {
        anyhow::bail!("URL must use HTTPS on the provider's official domain without credentials");
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::MatchStatus;

    fn listing(
        fixture: &Fixture,
        territory: &str,
        availability: EventAvailability,
        access_model: AccessModel,
        verified_at: DateTime<Utc>,
        expires_at: DateTime<Utc>,
    ) -> AvailabilityListing {
        AvailabilityListing {
            provider_id: "uefa-tv".to_owned(),
            match_identity: MatchIdentity::from_fixture(fixture).expect("fixture identity"),
            territory: territory.to_owned(),
            availability,
            access_model,
            account_required: Some(true),
            event_page_url: "https://www.uefa.tv/event".to_owned(),
            evidence_url: "https://www.uefa.tv/evidence".to_owned(),
            terms_url: Some("https://www.uefa.tv/terms".to_owned()),
            verified_at,
            expires_at,
        }
    }

    #[test]
    fn curated_catalog_contains_only_valid_provider_pages() {
        validate_catalog().expect("catalog is valid");
        assert!(catalog().iter().all(|provider| {
            provider.event_availability == EventAvailability::ProviderPage
                && provider.access_model == AccessModel::Unknown
                && provider.playback_mode == PlaybackMode::BrowserOnly
                && provider.match_url_template.is_none()
                && provider.territories.is_empty()
                && provider.competitions.is_empty()
        }));
    }

    #[test]
    fn provider_page_review_expires_after_thirty_days() {
        let provider = &PROVIDERS[0];
        assert!(!provider_page_review_expired(
            provider,
            NaiveDate::from_ymd_opt(2027, 1, 11).expect("date")
        ));
        assert!(provider_page_review_expired(
            provider,
            NaiveDate::from_ymd_opt(2027, 1, 12).expect("date")
        ));
    }

    #[test]
    fn official_urls_reject_http_credentials_and_lookalike_domains() {
        assert!(validate_official_url("https://www.uefa.tv/event", "uefa.tv").is_ok());
        assert!(validate_official_url("https://uefa.tv.example.org/event", "uefa.tv").is_err());
        assert!(validate_official_url("http://uefa.tv/event", "uefa.tv").is_err());
        assert!(validate_official_url("https://user:secret@uefa.tv/event", "uefa.tv").is_err());
    }

    #[test]
    fn provider_validation_requires_terms_for_access_claims() {
        let mut provider = PROVIDERS[0];
        provider.access_model = AccessModel::FreeAccount;
        assert!(validate_provider(&provider).is_err());

        provider.terms_url = Some("https://www.uefa.tv/terms");
        assert!(validate_provider(&provider).is_ok());
    }

    #[test]
    fn match_and_direct_play_capabilities_require_official_evidence() {
        let mut provider = PROVIDERS[0];
        provider.match_url_template = Some("https://www.uefa.tv/matches/{match_id}");
        assert!(validate_provider(&provider).is_err());
        provider.match_url_evidence_url = Some("https://www.uefa.tv/match-link-docs");
        assert!(validate_provider(&provider).is_ok());

        provider.playback_mode = PlaybackMode::AuthorizedMpv;
        assert!(validate_provider(&provider).is_err());
        provider.direct_play_evidence_url = Some("https://www.uefa.tv/direct-play-terms");
        assert!(validate_provider(&provider).is_ok());
    }

    #[test]
    fn country_codes_must_be_uppercase_iso_shaped_codes() {
        assert!(is_country_code("GB"));
        assert!(!is_country_code("gb"));
        assert!(!is_country_code("GBR"));
        assert!(!is_country_code("1B"));
    }

    #[test]
    fn availability_resolution_distinguishes_missing_region_listing_and_territory() {
        let fixture = crate::mock::fixtures()[0].clone();
        let now = Utc::now();
        let active_listing = listing(
            &fixture,
            "GB",
            EventAvailability::ConfirmedEvent,
            AccessModel::Subscription,
            now - chrono::Duration::days(1),
            now + chrono::Duration::days(1),
        );

        assert_eq!(
            resolve_availability(
                std::slice::from_ref(&active_listing),
                "uefa-tv",
                &fixture,
                None,
                now
            ),
            AvailabilityStatus::RegionNotSelected
        );
        assert_eq!(
            resolve_availability(&[], "uefa-tv", &fixture, Some("GB"), now),
            AvailabilityStatus::NoListing
        );
        assert!(matches!(
            resolve_availability(&[active_listing], "uefa-tv", &fixture, Some("US"), now),
            AvailabilityStatus::RegionMismatch(_)
        ));
    }

    #[test]
    fn availability_resolution_expires_old_listings_without_using_live_status() {
        let mut fixture = crate::mock::fixtures()[0].clone();
        let now = Utc::now();
        let stale_listing = listing(
            &fixture,
            "GB",
            EventAvailability::ConfirmedEvent,
            AccessModel::FreeAccount,
            now - chrono::Duration::days(10),
            now - chrono::Duration::seconds(1),
        );
        assert!(matches!(
            resolve_availability(&[stale_listing], "uefa-tv", &fixture, Some("GB"), now),
            AvailabilityStatus::Stale(_)
        ));

        fixture.status = MatchStatus::Live { minute: Some(20) };
        assert_eq!(
            resolve_availability(&[], "uefa-tv", &fixture, Some("GB"), now),
            AvailabilityStatus::NoListing
        );
    }

    #[test]
    fn region_specific_listing_takes_precedence_and_keeps_access_restrictions() {
        let fixture = crate::mock::fixtures()[0].clone();
        let now = Utc::now();
        let other_region = listing(
            &fixture,
            "US",
            EventAvailability::ConfirmedEvent,
            AccessModel::Free,
            now - chrono::Duration::hours(2),
            now + chrono::Duration::days(1),
        );
        let matching_region = listing(
            &fixture,
            "GB",
            EventAvailability::ConfirmedEvent,
            AccessModel::Subscription,
            now - chrono::Duration::hours(1),
            now + chrono::Duration::days(1),
        );

        let listings = [other_region, matching_region];
        let AvailabilityStatus::ConfirmedEvent(listing) =
            resolve_availability(&listings, "uefa-tv", &fixture, Some("GB"), now)
        else {
            panic!("expected matching confirmed listing");
        };
        assert_eq!(listing.access_model, AccessModel::Subscription);
        assert_eq!(listing.account_required, Some(true));
    }

    #[test]
    fn listing_validation_requires_official_sources_and_terms_for_restrictions() {
        let fixture = crate::mock::fixtures()[0].clone();
        let now = Utc::now();
        let mut listing = listing(
            &fixture,
            "GB",
            EventAvailability::ConfirmedEvent,
            AccessModel::Subscription,
            now,
            now + chrono::Duration::days(1),
        );
        let provider = &PROVIDERS[0];
        assert!(validate_listing(&listing, provider).is_ok());

        listing.terms_url = None;
        assert!(validate_listing(&listing, provider).is_err());
        listing.terms_url = Some("https://uefa.tv.attacker.example/terms".to_owned());
        assert!(validate_listing(&listing, provider).is_err());
        listing.terms_url = Some("https://www.uefa.tv/terms".to_owned());
        listing.expires_at = now;
        assert!(validate_listing(&listing, provider).is_err());
    }
}
