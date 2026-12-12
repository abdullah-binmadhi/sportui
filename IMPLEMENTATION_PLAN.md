# SportUI Implementation Plan

## Product direction

SportUI is a football-first, keyboard-driven matchday companion: quickly find a
match, follow its live state, and launch an authorized stream when one is
available. Follow Phaenna and Solus in interaction quality and architecture,
not feature count.

The terminal UI owns discovery, match information, and playback controls.
Playback should initially use an external `mpv` window; embedding live video
inside the terminal is a later experiment, not an MVP dependency.

## Product principles

- Make live state and its freshness obvious. Never present stale scores as live.
- Keep football data and stream access behind separate provider interfaces.
- Keep the keyboard path complete; mouse support is additive.
- Work well without a stream: scores, fixtures, and match details remain useful.
- Cache for fast startup, but identify cached data and provide refresh/retry.
- Use only data and streams available through authorized providers.

## Sketches

### Home — live matches first

```text
┌ SPORTUI ────────────────────────────────────────────────────────────────┐
│ Home  Fixtures  Leagues  Teams                              ? Help  ⚙ │
├────────────────────────────────────────────────────────────────────────┤
│ LIVE NOW  ·  Updated 12s ago                         [Refresh] [Search]│
│                                                                        │
│ Premier League                                                         │
│  ●  LIV  2 - 1  MCI     67'     Salah 51' · Haaland 62'            >  │
│  ●  ARS  0 - 0  CHE     HT      Half-time                          >  │
│                                                                        │
│ NEXT UP                                      FOLLOWING                 │
│ 14:30  NEW - TOT  Premier League              Arsenal                  │
│ 17:00  RMA - ATM  La Liga                     Premier League           │
│ 20:00  MIL - INT  Serie A                     [Manage favorites]       │
├────────────────────────────────────────────────────────────────────────┤
│ ↑↓ Navigate  Enter Match  f Follow  / Search  r Refresh  q Quit        │
└────────────────────────────────────────────────────────────────────────┘
```

### Match center — information works independently of video

```text
┌ SPORTUI / Premier League / Liverpool vs Manchester City ────────────────┐
│                         LIVE  67:14                                    │
│                   LIVERPOOL   2  -  1   MAN CITY                       │
│                   Salah 12', 51'     Haaland 62'                      │
├─────────────────────────────────────┬──────────────────────────────────┤
│ MATCH                               │ LIVE MATCH                       │
│ 12'  Goal     Salah                 │ Possession   LIV ██████ 54%      │
│ 38'  Yellow   Rodri                 │ Shots        LIV 12      8 MCI   │
│ 51'  Goal     Salah                 │ On target    LIV  5      4 MCI   │
│ 62'  Goal     Haaland               │ Corners      LIV  6      3 MCI   │
│                                     │                                  │
│ [Events] [Lineups] [Stats]          │ STREAM                           │
│                                     │ Open official provider page   >  │
├─────────────────────────────────────┴──────────────────────────────────┤
│ Data updated 12s ago · [Open broadcaster] [Follow match] [Refresh]    │
│ ← Back  Tab Sections  p Play/Pause*  +/- Volume*  ? Help              │
└────────────────────────────────────────────────────────────────────────┘
* Playback shortcuts apply only to provider-authorized mpv playback.
```

### Watch mode — terminal remains the match control surface

```text
┌ SPORTUI / NOW WATCHING ─────────────────────────────────────────────────┐
│ LIV 2 - 1 MCI  ·  67'  ·  Authorized stream / mpv (optional)           │
│                                                                        │
│  Playback: LIVE EDGE       Quality: Auto       Buffer: Healthy         │
│  [Open / Focus Player]  [Pause]  [Mute]  [Audio]  [Reconnect]          │
│                                                                        │
│  Latest: 67' — Substitution, Liverpool                                 │
│  [Return to match center]                         Data updated 12s ago │
└────────────────────────────────────────────────────────────────────────┘
```

## Phases

### Phase 0 — Validate providers and playback path

**Goal:** remove the biggest product risks before building around assumptions.

- Compare football data providers for fixtures, live scores, event timelines,
  lineups, statistics, update frequency, quotas, cost, and permitted use.
- Verify whether live data can be used in a distributed app and document
  attribution, caching, and rate-limit requirements.
- Separately identify authorized stream options and test the supported handoff
  or playback method. Do not assume a scores API grants video access.
- Decide the initial competition coverage and whether credentials are user
  supplied or managed by a service.

**Exit criteria:** one documented data provider and a tested stream path (or a
clear, useful score-only MVP if no appropriate stream integration is available).

**Research outcome:** see [Phase 0 provider research](PHASE_0_PROVIDER_RESEARCH.md).
The initial data-provider candidate is football-data.org v4, pending a real
account/API smoke test and confirmation of usage terms. The first release is
score-first and does not bundle video; stream support stays optional until an
authorized broadcaster handoff is confirmed.

### Phase 1 — TUI foundation and realistic mock experience

**Goal:** make the app navigable and testable before depending on live services.

- Establish a Rust/Ratatui/Crossterm app shell with Tokio background tasks,
  typed app messages, keyboard navigation, mouse support, overlays, help, and
  a consistent theme.
- Build Home and Match Center against representative mock fixtures, including
  loading, empty, offline, API-error, and stale-data states.
- Add resize handling and a narrow-terminal layout that keeps score, clock,
  and navigation usable.
- Introduce domain types for Competition, Team, Fixture, Score, MatchEvent,
  MatchStatus, and DataFreshness.

**Exit criteria:** the full home-to-match-center journey works using mock data,
with no blocking network work in the render/event loop.

**Implementation:** the initial shell is in place; run it with `cargo run`.
It includes Home, Fixtures, and Match Center screens, mouse/keyboard
navigation, a help overlay, compact layouts, typed mock football data, and
selectable stale/offline/error/empty states. `r` simulates an asynchronous
refresh in demo mode; the Phase 2 provider worker replaces that simulation
when credentials are configured.

### Phase 2 — Football data and live match center

**Goal:** replace fixtures with real, resilient data.

- Implement a provider adapter and normalize provider-specific data into the
  SportUI domain types.
- Show live and upcoming fixtures; add competition, team, and date browsing.
- Populate match score, status/clock, events, lineups, and statistics according
  to provider availability.
- Poll live matches at provider-compliant intervals; handle rate limits,
  partial results, reconnects, and clock/status transitions.
- Cache fixtures and match details locally; display the last successful update
  and distinguish cached data from fresh live data.

**Exit criteria:** a user can browse current fixtures and follow a live match;
network failure never silently makes old scores look current.

**Implementation status:** the football-data.org v4 adapter, provider-neutral
normalization, date/competition/team browsing, provider polling, rate-limit
handling, and SQLite fixture cache are implemented. An authenticated API smoke
test remains outstanding because `FOOTBALL_DATA_TOKEN` is not configured in
this environment. Match events, lineups, and statistics are displayed only
when included in the provider response and covered by the user's plan.

### Phase 3 — Authorized stream playback

**Goal:** connect the match experience to video without coupling it to one data
provider.

- Add a separate stream-provider interface that resolves a match to an
  authorized provider page or handoff action. Prefer opening the broadcaster's
  official page in the system browser; do not scrape, extract, or bypass DRM.
- Use `mpv` only for direct streams the provider explicitly authorizes and
  permits on the target platform. Use IPC only for supported controls.
- Show unavailable, region-restricted, expired, and unsupported stream states
  explicitly, with a way to open the provider directly where possible.
- Keep live match information available while the video is external.

**Exit criteria:** score-only use remains complete, and supported streams can be
launched and controlled without claiming SportUI supplies video rights.

**Implementation status:** the browser-handoff interface and `b` shortcut are
implemented for explicitly configured per-fixture HTTP(S) provider pages.
Invalid URLs and browser-launch errors are reported in the match center; no
link is shown as unavailable. SportUI does not scrape, extract, or play video.
No broadcaster has been identified or verified for this environment, so actual
authorized stream availability and the Phase 3 exit criterion remain
unverified. Region/expiry/format status cannot be distinguished without a
stream provider, and direct-stream/mpv playback is not implemented.

### Phase 4 — Personal matchday features

**Goal:** make SportUI useful between and across matches.

- Persist followed teams, competitions, preferred timezone, and UI settings.
- Add search and filters for teams, competitions, dates, and live status.
- Add a fixture calendar, kickoff countdowns, and optional match reminders.
- Add recent matches and replay resume only where replay metadata is available.
- Add player/team/competition pages and standings when the chosen data provider
  supplies reliable data.

**Exit criteria:** favorites and preferences persist across restarts, and a user
  can find matches without relying on the live-now list.

  **Implementation status:** followed teams/competitions, timezone, live-only and
  followed-only settings, and scheduled kickoff reminders persist in the existing
  per-user SQLite database. Search filters the selected date's matches, date
  browsing remains available with kickoff countdowns, and reminders alert in the
  TUI at kickoff when that date is loaded. Recent-history/replay resume and
  player/team/competition pages remain deferred: the current provider adapter
  does not supply the required history or page metadata.

### Phase 5 — Reliability, accessibility, and distribution

**Goal:** reach Phaenna/Solus-level finish without importing unrelated features.

- Add setup diagnostics for network/provider configuration and optional `mpv`.
- Cover provider normalization, stale-cache behavior, score/status transitions,
  keyboard flows, and playback failure paths with focused tests.
- Add safe configuration handling, logs that avoid credentials, and clear
  troubleshooting messages.
- Package and document installation, provider attribution, configuration, and
  supported platforms; add self-update only after the release mechanism is
  established.
- Consider a LAN phone remote/casting support only when it materially improves
  playback and the stream provider permits it.

**Exit criteria:** a fresh install can diagnose missing configuration, recover
from ordinary provider outages, and clearly explain unsupported capabilities.

**Implementation status:** `--diagnose` reports token configuration without
printing credentials, checks provider connectivity/authentication (making one
provider request), validates optional official-page URL configuration without
showing URL values, and checks for the platform browser launcher and optional
`mpv` executable. The score UI keeps cached data marked as stale after refresh
failure; targeted tests cover provider status classification, cache fallback,
normalization, missing-link browser fallback, and executable detection.
Configuration remains environment-based; no token is persisted and there is no
logging subsystem. `mpv` is diagnostic only: no authorized video provider or
playback path is implemented. Documentation covers source installation,
configuration, troubleshooting, provider terms/attribution caveats, and
platform limitations. Native installers, self-update, a Windows/macOS/Linux
release matrix, and fresh-account provider validation remain outstanding, so
the distribution portion of Phase 5 and its exit criteria are only partially
verified.

## Recommended implementation boundaries

```text
src/
  app/                 event loop, app state, commands/messages
  domain/              provider-independent football types
  providers/football/  fixtures, scores, match details
  providers/stream/    authorized stream resolution/handoff
  storage/             SQLite cache and local preferences
  playback/            mpv process lifecycle and IPC
  ui/                  home, fixtures, match center, settings, help
```

Keep the first release to one football data provider and one playback path.
Avoid putting provider JSON directly into UI state; adapters should normalize
data and surface provider limitations explicitly.

## Defer or exclude

- YouTube/Google account sync, Shorts, creator feeds, comments and voting.
- SponsorBlock; ad segments in a sports stream are not equivalent to skippable
  creator-video segments.
- Karaoke, music library, subtitle tooling, and video shader/upscaling controls.
- Offline downloads unless the authorized provider explicitly supports them.
- Multi-sport abstraction until football is working end to end.
- Embedded terminal video until external playback and match controls are stable.

## MVP definition

The MVP is complete when a user can open SportUI, see live and upcoming football
fixtures, follow a match's score/events with freshness clearly indicated, and
launch an authorized stream when supported. It must remain useful when no stream
is available and must not misrepresent unavailable or stale information.
