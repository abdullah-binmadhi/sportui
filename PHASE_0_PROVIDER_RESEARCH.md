# Phase 0 — Provider research and decisions

Research snapshot: 2026-12-12. Provider prices and terms can change; recheck
before selecting a paid plan or publishing an integration.

## Football data

| Provider | Relevant published offering | Fit and caveats |
| --- | --- | --- |
| [football-data.org](https://www.football-data.org/pricing) | Free: 12 competitions, delayed scores/schedules, fixtures and tables, 10 calls/minute. Free w/ Livescores: €12/month, live scores and 20 calls/minute. Free + Deep Data: €29/month, live scores, lineups/subs, scorers, bookings/cards and squads, 30 calls/minute. A statistics add-on is listed at €15/month. VAT may apply. | Good low-scope candidate with clear published tiers and top competitions on the coverage list. Free-tier delay is unsuitable for a live match center. Published pricing does not state precise data latency or establish redistribution, retention, attribution, or commercial-use rights. |
| [Sportmonks Football API](https://www.sportmonks.com/football-api/plans-pricing/) | Starter: from €29/month for 5 selected leagues and 2,000 API calls per entity per hour; the pricing page advertises live scores, events, lineups, statistics, and other data across plans. Growth starts at €99/month for 30 leagues. | Broader match detail is advertised at the entry paid tier, but five leagues may constrain coverage. Hourly call allowance is not a recommended polling interval. The available public pages did not settle redistribution and caching permissions. |
| API-FOOTBALL | Its pricing and API documentation pages returned HTTP 403 during this review. | Not evaluated sufficiently; do not base the first integration on assumptions about its current plans or terms. |

### Recommendation

Use **football-data.org v4 as the first adapter candidate**, not as a hardwired
product dependency. Its published €29/month Deep Data tier lists the live
scores, events (scorers and cards), and lineups that cover the initial match
center, for up to 12 competitions. Keep the provider behind the planned
football-data interface so Sportmonks or another source remains replaceable.
Do not enable a paid integration until an API smoke test confirms actual
response fields, observed latency, and quota behavior, and the provider's
terms are checked for the intended distribution model.

For development, use fixtures/mock data and do not require a provider token.
For a later direct-to-provider integration, start with a user-supplied token
stored locally; never ship a shared provider secret in the client. Before
public distribution, confirm that this credential model and display/caching
behavior comply with the provider's terms. No provider account or token was
available in this workspace, so no authenticated API request was tested.

## Video and handoff

Broadcast availability depends on the user's country, subscription, and the
specific match. No broadcaster or authorized stream entitlement was identified
for this project, so there is no provider-specific stream URL or playback path
to validate. The workspace has `xdg-open` and `mpv` installed, but their
presence does not establish that a broadcaster permits playback through them.

**Decision:** keep video optional. The first usable release must work as a
score-and-match-information TUI without video. If later configured for a
broadcaster, hand off to that provider's official page in the system browser.
Use `mpv` only where a provider explicitly supplies or permits a direct
playback URL and its platform/DRM conditions allow it; do not scrape links,
extract protected streams, or bypass authentication/DRM. No browser or stream
launch was attempted because no authorized provider account or target URL is
configured.

## Phase 0 disposition

- **Data:** football-data.org v4 is the preferred first candidate, subject to
  account-based smoke testing and terms confirmation. Start with a limited
  competition set; do not promise a refresh rate until measured against the
  selected plan's quota and actual provider latency.
- **Credentials:** user-supplied/local for development and an initial
  direct-to-provider model; no centrally managed key or backend is assumed.
- **Coverage:** begin with selected competitions from football-data.org's
  published 12-competition offering; finalize the exact set after checking
  availability against the user's intended leagues.
- **Video:** score-only is the reliable MVP; official-browser handoff is an
  optional later integration. Direct `mpv` playback remains unvalidated and
  provider-dependent.
- **Gate before Phase 2 live-data work:** obtain a provider token, exercise
  fixtures and match-detail endpoints, measure updates and quota behavior,
  and record applicable attribution, retention, caching, and redistribution
  terms. If those requirements are unsuitable, retain a useful score-only
  MVP and evaluate an alternative provider.

## Sources

- [football-data.org pricing](https://www.football-data.org/pricing)
- [football-data.org coverage](https://www.football-data.org/coverage)
- [football-data.org v4 API documentation](https://docs.football-data.org/general/v4/index.html)
- [football-data.org Match resource (fields, status values, and date filters)](https://docs.football-data.org/general/v4/match.html)
- [Sportmonks Football API plans and pricing](https://www.sportmonks.com/football-api/plans-pricing/)
- [Sportmonks Football API overview](https://www.sportmonks.com/football-api/)
