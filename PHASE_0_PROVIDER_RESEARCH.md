# Phase 0 — Provider research and decisions

Research snapshot: 2026-12-12. Prices, coverage, product terms, and service
availability change; recheck them before committing to a provider or releasing
an integration. This is a technical shortlist, not legal advice or a rights
clearance.

## Separate data from media rights

A football-data API can supply fixtures and scores without supplying video
rights. A TV-station listing, public playlist, reachable URL, or user account
does not by itself establish permission for SportUI to play, link to, cache, or
redistribute a match. Keep the football-data provider, media-availability
provider, and playback backend as separate integrations.

## Football-data provider shortlist

| Provider | Published offering observed | Fit and caveats |
| --- | --- | --- |
| [football-data.org](https://www.football-data.org/pricing) | Free: 12 competitions, delayed scores/schedules, fixtures/tables, 10 calls/min. Free w/ Livescores: €12/month, live scores, 20 calls/min. Free + Deep Data: €29/month, live scores, lineups/subs, scorers, cards/bookings and squads, 30 calls/min. Statistics add-on listed at €15/month; VAT may apply. | Best first adapter for a small competition set and already implemented. Free delay is unsuitable for a live center. Verify exact response fields, latency, plan coverage, caching, attribution, redistribution and commercial-use terms. |
| [Sportmonks](https://www.sportmonks.com/football-api/plans-pricing/) | Starter starts at €29/month for 5 selected leagues and 2,000 calls per entity/hour; Growth starts at €99/month for 30 leagues and 2,500 calls per entity/hour. The site advertises fixtures, live scores, events, lineups, statistics, and TV-station data. | Strong paid alternative when coverage or match-detail gaps justify it. The hourly allowance is not a polling recommendation. TV-station metadata is not a playable stream, entitlement, or commentary-language feed. Confirm contractual display/caching/redistribution rights. |
| [OpenLigaDB](https://www.openligadb.de/) | Public JSON API; no authentication is required for reads. The site describes a community-maintained sports-results database and publishes data under ODbL. Coverage includes German competitions and some international events. | Useful for German/regional coverage, local demos, or an independently selectable community source. User-entered data and no documented production SLA make it unsuitable as a silent live-score fallback without freshness/quality checks. |
| [TheSportsDB](https://www.thesportsdb.com/api.php) | Free sports JSON API for data and artwork. Its current page advertises a $9/month supporter tier with a production key, V2 API, and two-minute livescores. | Consider for team/league/venue artwork and metadata. Test event coverage, response completeness, latency, rate limits, and terms before using it for live scores. |
| [API-FOOTBALL / API-Sports](https://www.api-football.com/) | Pricing and documentation pages returned HTTP 403 to this research environment. | Keep on the evaluation list, not in the initial release. Current plan details, terms, exact coverage, and redistribution permissions could not be verified here. |

### Selection and integration rules

1. Keep football-data.org as the initial source because the adapter already
   exists; do not build every alternative up front.
2. Before adding an alternative, compare the user's target competitions,
   event/lineup/stat fields, observed latency, stable identifiers, quota,
   outages, credentials, cost, attribution, caching, display, and
   redistribution terms.
3. Use a provider-neutral domain model and keep source identity and
   provider-specific IDs in the adapter/cache boundary. Do not mix scores or
   events from providers without an explicit fixture crosswalk and visible
   source/freshness state.
4. Treat provider response schemas, quotas, plan-dependent fields, and
   attribution as testable contracts. Use fixtures/mocks for tests; an
   authenticated smoke test requires the user's own token and account.
5. Never bundle a shared provider secret in the client. The current design
   reads a user-supplied football-data.org token from the local environment;
   verify that model against the provider's current terms before distribution.

## Media providers, commentary, and playback

No broadcaster, stream entitlement, or approved media API has been identified
for this project. The score-only product remains the dependable path. Sportmonks
TV-station information can help discover where a broadcast may be listed, but
does not grant access or report an audio feed unless explicitly documented.

The repositories below were reviewed only at a high level. Their existence,
activity, or open-source license does not establish that linked broadcasts are
authorized:

| Source | Observed shape | Product decision |
| --- | --- | --- |
| [iptv-org/iptv](https://github.com/iptv-org/iptv) | Community playlist of links described as publicly available; the README says maintainers do not control destinations and believe links were made public by rights holders. | Potential playlist-format/UI test source only after individually checking rights. Repository license is not a license to the underlying video. |
| [Free-TV/IPTV](https://github.com/Free-TV/IPTV) | Community M3U playlist of free-to-air channels; not a match fixture API. | Do not assume a listed channel carries a specific match or has an authorized feed for the user. |
| [yowmamasita/live-sports-public](https://github.com/yowmamasita/live-sports-public) | Aggregator with source health checks, generated playlists, and an HLS proxy. | Technically demonstrates a local proxy topology, but depends on upstream sources, active network probing, and rights the repository does not establish. Not a SportUI dependency. |
| [Lunatic16/daddylive-stream-resolver](https://github.com/Lunatic16/daddylive-stream-resolver) and [ppv-hls-proxy](https://github.com/Lunatic16/ppv-hls-proxy) | Descriptions/README discuss resolving embeds, decrypting player data, request-header workarounds, or proxying protected-source playback. | Excluded. Do not implement embed extraction, access-handshake replay, header workarounds, or DRM/authentication bypass. |
| [IPTV-m3u_ddy](https://github.com/bagol-adrn/IPTV-m3u_ddy) | Prebuilt source-specific playlists; last repository push observed in May 2025. | Fragile to source/domain changes, with no verified rights or freshness guarantee. Not a provider dependency. |

Keep three user preferences and capabilities distinct:

- **UI locale** (candidate first set: English, Arabic, Spanish) translates
  SportUI's own labels and help.
- **Commentary language** is a provider-confirmed audio track available for
  that event, region, and entitlement.
- **Subtitles/captions** are separate tracks and must be reported separately.

Use BCP 47 tags for language metadata. A saved Arabic preference cannot create
an Arabic commentary feed. With browser handoff, the broadcaster's app owns
track selection. With an authorized `mpv` source, SportUI can select only the
tracks the media exposes. `mpv` documents audio-track cycling/selection, but
that player capability does not mean a given stream offers multiple languages.
Arabic TUI localization also needs a terminal-specific check for glyphs,
right-to-left ordering, and cursor behavior before it is promised.

## Phase 0 disposition

- **Initial data source:** keep football-data.org v4; authenticated API
  behavior and terms remain unverified in this workspace.
- **Alternatives:** OpenLigaDB is now an explicit, selectable adapter for
  community/German coverage, subject to ODbL attribution and current terms.
  Evaluate Sportmonks for paid breadth and TheSportsDB for metadata/artwork;
  reassess API-FOOTBALL only when its official pricing, docs, and terms are
  available.
- **Credentials:** user-supplied/local for development; never ship a shared
  secret. Confirm this model is permitted before distribution.
- **Video:** score-only remains the reliable MVP. Add official browser handoff
  only after a broadcaster is identified and authorized. Direct `mpv` playback
  is conditional on explicit provider permission and platform support.
- **Commentary:** no supported Arabic, English, or Spanish match feeds are
  verified. Build a language selector only when an authorized provider reports
  those event-specific tracks.
- **Gate before any provider expansion:** test the target competitions,
  representative live and non-live responses, update latency, rate limits,
  cache behavior, attribution, and legal/contractual use. Add one provider at
  a time; retain a useful score-only mode if terms or coverage do not fit.
- **Gate before media playback:** establish entitlement, territory, rights,
  and permitted handoff/direct-play behavior. Use local or rights-cleared
  samples for player development; do not use unofficial resolvers as test
  infrastructure.

## Sources

- [football-data.org pricing](https://www.football-data.org/pricing)
- [football-data.org coverage](https://www.football-data.org/coverage)
- [football-data.org v4 API documentation](https://docs.football-data.org/general/v4/index.html)
- [football-data.org Match resource](https://docs.football-data.org/general/v4/match.html)
- [Sportmonks plans and pricing](https://www.sportmonks.com/football-api/plans-pricing/)
- [Sportmonks Football API](https://www.sportmonks.com/football-api/)
- [OpenLigaDB overview and data license](https://www.openligadb.de/)
- [OpenLigaDB API documentation](https://api.openligadb.de/)
- [TheSportsDB API and current plan summary](https://www.thesportsdb.com/api.php)
- [API-FOOTBALL](https://www.api-football.com/)
- [mpv manual: audio-track controls](https://mpv.io/manual/stable/)
- [iptv-org/iptv README and legal note](https://github.com/iptv-org/iptv)
- [Free-TV/IPTV](https://github.com/Free-TV/IPTV)
- [live-sports-public](https://github.com/yowmamasita/live-sports-public)
- [daddylive-stream-resolver](https://github.com/Lunatic16/daddylive-stream-resolver)
- [ppv-hls-proxy](https://github.com/Lunatic16/ppv-hls-proxy)
- [IPTV-m3u_ddy](https://github.com/bagol-adrn/IPTV-m3u_ddy)
