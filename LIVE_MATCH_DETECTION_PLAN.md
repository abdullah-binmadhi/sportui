# All-League Live Match Detection Plan

**Status:** initial live-feed implementation added; authenticated coverage
verification and reliability canary remain outstanding. This plan covers
football scores and live status, not video playback.

## What is happening now

SportUI's Live panel is not a global live-score feed:

- The active provider in the investigation was OpenLigaDB, configured for
  `bl1` (Bundesliga). With no competition selected, the adapter requests that
  one league; selecting a competition requests that league instead. It never
  requests all competitions for the Live panel.
- OpenLigaDB's match payload contains `matchIsFinished`, but no confirmed
  in-progress status or live minute. SportUI therefore marks an unfinished
  match after kickoff `STATUS UNKNOWN`. The UI's `is_live()` filter includes
  only confirmed `Live` and `HalfTime` states, so unknown matches do not appear
  in **LIVE NOW**. This is intentional protection against false-live labels.
- OpenLigaDB is polled every five minutes. Its catalog refresh/change checks
  are schedule mechanisms, not a reliable live-status feed.
- The adapter currently drops the catalog's `sport` metadata. The 2026
  OpenLigaDB response contained 89 entries: 54 `Fußball`, 1 `Frauenfußball`,
  5 `Eishockey`, and 29 `Test`. The league picker can therefore advertise
  non-football and test entries as if they were normal football competitions.

**Investigation snapshot (2026-12-12, approximately 07:43 UTC):**

- `cargo run --release -- --diagnose` reached OpenLigaDB and reported 5
  fixtures for `bl1` on the current UTC date, while explicitly noting that
  live status is not confirmed.
- OpenLigaDB's `pl/2026` response had four matches for that date, all
  unfinished but scheduled for 15:00Z or 17:30Z. Its records exposed
  `matchIsFinished`, not a live/period status.
- An unauthenticated football-data.org v4 request returned a catalog of 192
  competitions, but the current-date matches response was empty and carried
  `permission: null`; an `IN_PLAY` query also returned zero. This does not
  establish account-level match coverage.
- API-Football's live-fixtures endpoint returned HTTP 403 with “Missing
  application key”. The endpoint cannot be validated for live data without an
  account key.
- ESPN's public, undocumented EPL scoreboard returned four scheduled events
  in the probe. It is not a dependable production integration.

These snapshots do not prove that no matches elsewhere were live. They show
that the currently configured feed cannot confirm them.

## Provider decision

| Candidate | What the probe establishes | Suitability |
|---|---|---|
| **API-Football / API-Sports** | The live endpoint candidate is `/fixtures?live=all`; an unauthenticated request is rejected because an application key is required. | **Preferred for an authenticated proof-of-coverage**, pending a key, plan/terms review, and successful live-event tests across the in-scope leagues. Do not call it verified yet. |
| **football-data.org v4** | Its match model has explicit status values; the existing adapter maps `IN_PLAY` and `PAUSED` correctly. Anonymous match requests did not establish usable coverage. | A viable alternative/fallback only if a real account plan confirms all required competitions, live status, polling allowance, and freshness. |
| **OpenLigaDB** | Public schedule/score data and a season competition catalog work. The current match schema does not confirm in-progress status. | Keep as a schedule fallback and competition discovery source; do not use it as the source of truth for a Live badge. Filter its catalog by football sport and exclude test leagues from normal browsing. |
| **ESPN public scoreboard** | One league-specific endpoint returned schedule data without a key. | Do not ship: undocumented, league-by-league, and no support/coverage contract. |

**Provisional choice:** run the first authenticated coverage spike against
API-Football. It becomes the live source only if it passes the league-by-league
coverage and live-status tests below. If it does not, test a football-data.org
plan or another documented provider before implementing the production adapter.
Do not silently combine different providers' scores or IDs.

## Product and data requirements

1. Define “all leagues” as a versioned in-scope list, initially the real
   football and women's-football competitions in the current catalog. Exclude
   `Test` and non-football sports. The provider's own coverage catalogue must
   be compared against that list before we claim complete coverage.
2. The Live panel must use a provider endpoint that returns all currently live
   fixtures available to the configured account, independent of the league
   selected on the Fixtures screen. A provider with only per-league endpoints
   needs bounded fan-out and an explicit coverage report.
3. Use only provider-confirmed states for `LIVE` and `HT`; include first half,
   second half, extra time, penalties, and any provider-defined paused state
   only after mapping its documented semantics. Scheduled, delayed, abandoned,
   postponed, finished, and unknown are distinct states. Kickoff time alone
   must never promote a match to live.
4. Every live record must carry its source, source match ID, competition ID,
   provider update time (when supplied), and SportUI fetch time. IDs are
   namespaced by provider. Cross-provider matches are not merged without a
   tested stable match mapping.
5. Show freshness and coverage alongside results. On provider failure, retain
   the last snapshot but mark it stale, show the last successful update, and
   never make stale results look live.
6. Honor provider terms, request quotas, and documented minimum polling
   intervals. Keep API keys out of logs, diagnostics, URLs, and persisted
   fixture data.

## Proposed shape

```text
Provider coverage catalog ──> supported football leagues + coverage report
                                      │
Live fixtures endpoint ──> validate status ──> normalize + namespace IDs
                                      │
Schedule provider ───────────────────┴──> live snapshot/cache ──> LIVE NOW
                                                                    │
                              league filter (optional) <────────────┘
```

Keep the Live panel's query independent from the current competition/date
selection. If the selected API cannot cover every in-scope league, show which
leagues are covered and which are not; do not imply that an empty result means
no world-wide matches exist.

### TUI sketch

```text
┌ LIVE NOW · API-FOOTBALL · 3 confirmed · checked 10:43 UTC ──────────┐
│ 1  Premier League       Arsenal  1–0  Everton       LIVE 34'        │
│ 2  La Liga              Sevilla  0–0  Girona        HT              │
│ 3  Women's Bundesliga   Essen    0–1  Wolfsburg     LIVE 62'        │
│                                                                      │
│ Coverage: 55/55 in-scope competitions · 1 unsupported · 0 stale     │
│ ↑↓ match · Enter details · c filter league · r refresh · ? help     │
└──────────────────────────────────────────────────────────────────────┘
```

If there are no confirmed live events, the screen should distinguish:

```text
No confirmed live matches in the provider's 55/55 covered competitions.
Last checked 10:43 UTC · data current
```

from an outage or incomplete catalogue:

```text
Live data unavailable · showing stale snapshot from 10:38 UTC
Coverage incomplete: 49/55 in-scope competitions
```

## Phased implementation

### Phase A — Scope and authenticated provider spike

**Status: local scope rules implemented; account verification is blocked on
API-Football credentials.** OpenLigaDB catalog entries now require football
sport metadata, include women's football, and exclude other sports and
test/friendly entries. This is a dynamic discovery scope, not a hard-coded
master list; the API-Football account still must be compared against it.

- Turn the current provider catalog into a reviewed in-scope list: exclude
  `Test` and non-football sports, and decide whether women's competitions are
  included (recommended: yes).
- Obtain an API-Football key through the user's own account; never request or
  commit the key in chat/source control. Review account coverage, rate limits,
  live delay, caching and attribution terms.
- Test `fixtures?live=all`, league coverage, and representative match detail
  responses using the account. Save only sanitized fixtures/status examples
  as test data.
- Compare provider coverage with every in-scope competition, recording
  supported, unsupported, or unknown. Include at least one known live match
  across multiple leagues and one scheduled/finished match as negative
  controls. If no live match occurs during the test, repeat during known
  fixtures rather than treating an empty response as proof of correctness.
- **Exit:** the account returns documented, confirmed live statuses, covers
  every required competition or explicitly lists gaps, and permits the polling
  frequency the product needs. Otherwise evaluate another documented API.

### Phase B — Provider contracts and status normalization

**Status: adapter, status mapping, and OpenLigaDB catalog filtering
implemented; API-Football coverage comparison remains.** The optional
API-Football adapter calls the global live endpoint, normalizes documented
live/half-time/finished statuses, filters unconfirmed states, removes
duplicate fixture IDs, and keeps unknown provider states non-live. It does
not yet load or compare the account's competition catalog against SportUI's
full in-scope list.

- Add a separate live-feed provider contract: coverage catalogue, live
  snapshot, status metadata, source IDs, provider update time, quota and retry
  information.
- Add an API-Sports adapter only after Phase A passes. Keep football-data.org
  and OpenLigaDB behind their existing boundaries; do not invent live states
  for OpenLigaDB.
- Extend the normalized domain status model for documented live periods and
  preserve unknown provider status values as unknown/delayed.
- Filter catalogs by sport type and retain provider competition IDs/codes.
- **Exit:** fixture contract tests cover each status and malformed/partial
  payloads; IDs from separate sources cannot collide.

### Phase C — All-league polling and reliability

**Status: independent polling and basic recovery implemented; end-to-end
failure simulation remains.** The live feed is independent from the selected
schedule provider and polls every 15 minutes. Successful snapshots are
persisted in SQLite, restored as stale for up to 30 minutes after restart,
then expired. HTTP 429 `Retry-After` is honored with the 15-minute minimum;
other failures use capped exponential backoff with jitter. Tests cover
backoff bounds, Retry-After, stale transition, and expiry.

- Fetch the provider's global live endpoint once per poll where available.
  Avoid one request per league unless the provider requires it and the account
  quota safely permits bounded concurrency.
- Enforce throttling at the HTTP-request layer, including nested provider
  calls. The current service-level spacing does not pace multiple requests
  made inside one OpenLigaDB `matches_on` call.
- Honor `Retry-After`, apply capped exponential backoff with jitter to
  transient failures, and distinguish authentication, quota, schema, and
  network errors.
- Keep a last-known live snapshot with timestamps and stale state. Remove a
  match from Live only on an explicit provider transition or a conservative
  expiry policy; never keep it live indefinitely after a polling outage.
- **Exit:** outage/429/schema-change simulations preserve useful stale data,
  recover automatically, and never label stale matches fresh/live.

### Phase D — Global Live panel

**Status: global display and match-center selection implemented; account
coverage counts remain unavailable.** Home displays the feed independently
of the selected schedule league/date, allows selection with arrows and Enter,
and shows account coverage as unverified. Live-feed fixture IDs are kept out
of schedule-provider preferences/reminders and official page-ID mappings.
Retained results lose their LIVE status on errors.

- Populate **LIVE NOW** from the all-live snapshot, not
  `visible_fixtures()` for the selected league/date.
- Keep league filters as optional narrowing controls; the unfiltered Live
  view spans every covered competition.
- Show provider, number of covered/in-scope competitions, last successful
  fetch, freshness, and an explicit incomplete-coverage state.
- Keep unknown or unsupported states visible under a separate “Status
  unconfirmed” group, never under Live.
- **Exit:** a live fixture from any supported league appears without changing
  the Fixtures league selector; empty results and provider failures are
  distinguishable.

### Phase E — Verification and release gate

**Status: deterministic contract checks and a credential-gated diagnostic
implemented; live canary remains blocked.** Mock tests cover multiple
competitions, duplicate fixtures, unconfirmed statuses, partial payloads, and
HTTP 429. `--diagnose` reports returned/live counts and explicitly marks
account coverage unverified without printing the key or raw response.

- Use deterministic mock-server tests for all statuses, multiple leagues,
  duplicates, malformed payloads, provider errors, rate limits, stale
  snapshots, midnight/time-zone boundaries, and recoveries. The global live
  endpoint is a single unpaginated request.
- Add a credential-gated smoke command that reports only counts, coverage,
  status categories, freshness, and errors—never the key or raw response.
- Run a live canary during actual matches in several leagues and compare
  against the provider's own event pages. Repeat across at least two match
  windows and an end-to-end provider outage/rate-limit simulation. A key is
  not configured in this environment, so this credential-gated check cannot
  be performed here.
- Document exactly which competitions/plan and polling interval were
  verified. Release only with all in-scope competitions covered, or with
  gaps clearly shown.

## Reliability expectations

“100% reliable” cannot be promised for third-party feeds: providers, networks,
and upstream scorers can fail or report late. The measurable goal is complete
coverage of an explicitly agreed competition set under the selected account,
confirmed status semantics, a documented freshness target, automatic recovery,
and honest stale/unsupported states. No API key or authenticated test is
currently available in this environment, so provider selection remains
provisional until Phase A.

## References and probes

- [OpenLigaDB](https://www.openligadb.de/) and
  [API samples](https://github.com/OpenLigaDB/OpenLigaDB-Samples): public,
  community-maintained sports data; ODbL terms apply.
- [football-data.org v4 quickstart](https://www.football-data.org/documentation/quickstart)
  and [Match resource](https://docs.football-data.org/general/v4/match.html):
  token/account coverage and explicit match status.
- [API-Football v3 documentation](https://www.api-football.com/documentation-v3#tag/Fixtures/operation/get-fixtures):
  preferred candidate documentation; authenticated response still needs
  verification.
- Probe time: 2026-12-12. OpenLigaDB catalog returned 89 entries; football-data
  anonymous match probes returned no current fixtures; API-Football rejected
  the live request without an application key; the ESPN endpoint was not
  considered a supported provider.
