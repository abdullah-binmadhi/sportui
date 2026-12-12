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
- Keep football data, authorized media access, and playback behind separate
  interfaces; one provider's data access never implies video rights.
- Keep the keyboard path complete; mouse support is additive.
- Work well without a stream: scores, fixtures, and match details remain useful.
- Cache for fast startup, but identify cached data and provide refresh/retry.
- Use only data and streams available through authorized providers.
- Never infer a stream's territory, entitlement, or commentary language from a
  fixture, user locale, or URL.
- Keep live playback responsive: neutral/low-latency defaults, with expensive
  picture processing opt-in and easy to disable.

## Inspiration from Phaenna and Solus

Borrow [Phaenna](https://github.com/abdullah-binmadhi/Phaenna)'s useful
settings categories, not its implementation or every preset: per-control
picture grading (brightness, contrast, saturation, gamma, hue, and sharpness),
a 10-band audio EQ, selectable GPU scalers, debanding, optional shader stages,
and performance profiles. [Solus](https://github.com/abdullah-binmadhi/Solus)
and Phaenna also demonstrate keeping player controls and playback settings
explicit instead of mixing them into unrelated match data. Use the
[mpv manual](https://mpv.io/manual/master/) as the reference for supported
player controls and output-driver limitations.

SportUI should adapt these controls for live football and commentary. Start
with neutral picture/audio and built-in scaling; add commentary-focused audio
presets and low-latency performance options. Anime-specific presets, heavy
shader chains, and frame interpolation are not sensible defaults for live
sports. Any enhancement is opt-in, can be reset immediately, and is only
available when SportUI controls an authorized playback path. A browser
handoff leaves picture/audio settings to the broadcaster's player.

## Provider strategy

SportUI has three distinct integrations:

1. **Football data** supplies fixtures, scores, events, lineups, and statistics.
2. **Media availability** supplies official viewing options and verified
   territory, entitlement, and audio-track metadata.
3. **Playback** opens an official provider page or, only when expressly allowed,
   starts an authorized direct stream in `mpv`.

The current data adapters are football-data.org v4 and an explicitly selected
OpenLigaDB integration for community/German league coverage. Keep
football-data.org as the default when its token is configured; do not silently
merge or switch sources. The Phase 0 research document tracks additional
candidates and what must be verified before an adapter is selected. Provider
selection must consider data coverage, freshness, quotas, stable IDs,
attribution, storage/redistribution terms, and cost—not just whether an
endpoint returns JSON.

Potential data providers:

| Provider | Best-fit role | Current assessment |
| --- | --- | --- |
| [football-data.org](https://www.football-data.org/) | Initial fixtures, scores, events, lineups, and tables | Adapter implemented; coverage and fields depend on the subscription tier. |
| [Sportmonks](https://www.sportmonks.com/football-api/) | Paid broad-coverage alternative with rich match data and TV-station metadata | Strong candidate for a later adapter; TV-station data does not imply audio-language metadata or playback entitlement. |
| [OpenLigaDB](https://www.openligadb.de/) | Open/community results, especially German leagues; development or regional fallback | Selectable adapter implemented; ODbL data and community-maintained with no production SLA established here. Live state is not confirmed by the adapter. |
| [TheSportsDB](https://www.thesportsdb.com/api.php) | Team, league, venue, and artwork metadata; possible secondary score source | Free API plus paid features; not selected as the live-score source without field/freshness testing. |
| [API-FOOTBALL](https://www.api-football.com/) | Candidate for later comparison | Pricing and documentation were inaccessible to this research run; terms and exact plan coverage remain unverified. |

This is a shortlist, not a promise to ship every adapter. Add a provider only
when it fills a documented coverage gap and passes a contract, quality, and
terms review. Avoid silent cross-provider merging: IDs, match status, update
times, and event semantics differ. If fallback is ever added, show the active
source and freshness and use an explicit crosswalk for fixture identity.

The football-data.org date query returns all competitions available to the
configured account plan, with no SportUI-side competition filter. OpenLigaDB
is currently configured for one league shortcut per run. Neither source
guarantees worldwide coverage or free live scores.

No broadcaster or authorized stream API has been selected. A broadcaster's
official website/app is the preferred handoff. Public playlists, a working
HTTP URL, an API that lists a TV station, or a stream resolver do not establish
rights to play or redistribute a match.

## Language and commentary model

Keep these preferences independent:

- **UI language:** labels/help and localized dates. Arabic, English, and
  Spanish are candidate locales; Arabic terminal rendering needs a separate
  glyph, shaping, and right-to-left usability check.
- **Commentary/audio language:** an audio track actually offered by the
  authorized provider for this event and entitlement.
- **Subtitles/captions:** a separate track capability; never imply that
  commentary language guarantees captions.

Represent languages with BCP 47 tags (for example `ar`, `en`, `es`, or a
provider-supplied regional tag). Show an audio selector only when the provider
or player reports available tracks. A browser handoff may require the user to
choose audio in the broadcaster's own app. With an authorized `mpv` source,
SportUI may select among the tracks the media exposes; it cannot synthesize a
missing Arabic, English, or Spanish commentary feed. Save a preferred language
as a preference, but fall back visibly when that language is unavailable.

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

Names remain complete in the fixture view and metadata aligns after the
longest team name in the visible group. At narrow terminal widths, Phase 6
should reflow or compact the fixture rows without letting names collide with
status text or making the selected match unclear.

### League and match selection — provider-backed coverage

```text
┌ SPORTUI / FIXTURES ───────────────────────────────────────────────────────────────────┐
│ Competition [Premier League ▾]  Date [Today ▾]  Matches [Live + Upcoming ▾]          │
│ Provider: football-data.org · available competitions depend on account plan          │
├───────────────────────────────────────────────────────────────────────────────────────┤
│ 15:00  Arsenal                     vs  Liverpool                 SCHEDULED       >   │
│ 17:30  Manchester City             vs  Chelsea                   LIVE  1-0       >   │
│                                                                                       │
│ SELECTED MATCH                                                                        │
│ Manchester City 1 - 0 Chelsea · 34'                                                   │
│ Watch: Official provider page                                  [Open provider]       │
│ Commentary: [English ▾]   Available: English, Arabic*                               │
├───────────────────────────────────────────────────────────────────────────────────────┤
│ *Only source-reported tracks are selectable                                            │
└───────────────────────────────────────────────────────────────────────────────────────┘
```

“All leagues” means every competition the selected data provider exposes to
the configured account or league setting; it is not a promise of a universal
free fixture feed. If the source has no competition catalog or media/audio
metadata, show that limitation instead of fabricating choices.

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
│ [Events] [Lineups] [Stats]          │ WATCH                            │
│                                     │ Official provider page       >   │
│                                     │ Audio: English (selected) ▾*      │
├─────────────────────────────────────┴──────────────────────────────────┤
│ Data updated 12s ago · [Open broadcaster] [Follow match] [Refresh]    │
│ ← Back  Tab Sections  p Play/Pause*  +/- Volume*  ? Help              │
└────────────────────────────────────────────────────────────────────────┘
* Playback shortcuts apply only to provider-authorized mpv playback.
* The selector lists only provider-confirmed tracks, such as Arabic, English,
  or Spanish when offered for this event and entitlement.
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

### Playback quality — only for a controllable authorized player

```text
┌ SPORTUI / PLAYBACK SETTINGS ──────────────────────────────────────────────────────────┐
│ Manchester City vs Chelsea · mpv · authorized source                                  │
│ Preset [Neutral ▾]                                      Profile [Low latency ▾]       │
├───────────────────────────────────────┬───────────────────────────────────────────────┤
│ PICTURE                               │ COMMENTARY AUDIO                              │
│ Brightness  ─────●────  0            │ Track [English ▾]                             │
│ Contrast    ─────●────  0            │ EQ [Commentary clarity ▾]                     │
│ Saturation  ─────●────  0            │ 31  62 125 250 500 1k  2k  4k  8k 16k Hz     │
│ Gamma       ─────●────  0            │  0   0   0   0   0   0   0   0   0   0 dB   │
│ Hue         ─────●────  0            │                                               │
│ Sharpness   ─────●────  0            │ [Reset audio]                                 │
├───────────────────────────────────────┴───────────────────────────────────────────────┤
│ Upscaler [Spline36 ▾]  Deband [Off ▾]  GPU load: normal  [Reset all]                 │
│ Heavy filters can add latency or dropped frames; browser playback is controlled by   │
│ the broadcaster.                                                                     │
└───────────────────────────────────────────────────────────────────────────────────────┘
```

## Phases

### Phase 0 — Validate providers and playback path

**Goal:** remove the biggest product risks before building around assumptions.

- Compare football data providers for coverage, fixtures, live scores, event
  timelines, lineups, statistics, freshness, stable IDs, quotas, cost, and
  permitted storage, attribution, display, and redistribution.
- Verify whether live data can be used in a distributed app and document
  attribution, caching, and rate-limit requirements.
- Maintain a separate media-provider review: rights/entitlement, supported
  territories, official handoff, direct-play permission, device restrictions,
  and any event-specific language/track metadata.
- Select media-provider candidates only after the target country and
  competitions are known; broadcaster rights and commentary languages vary by
  territory and event.
- Test playback only with a local or rights-cleared sample. Do not treat
  publicly reachable playlists, TV-station metadata, or unofficial resolvers
  as authorization.
- Benchmark `mpv` features and latency on representative target hardware before
  making GPU shaders, interpolation, or AI upscaling part of a default profile.
- Decide the initial competition coverage and whether credentials are user
  supplied or managed by a service.

**Exit criteria:** one documented data provider with a verified usage model,
plus either an authorized, tested media path or an explicit score-only MVP.
Commentary languages remain unpromised until an authorized source reports them.

**Research outcome:** see [Phase 0 provider research](PHASE_0_PROVIDER_RESEARCH.md).
football-data.org v4 remains the initial data adapter, subject to authenticated
field/quota testing and terms confirmation. Sportmonks, OpenLigaDB, and
TheSportsDB are documented alternatives for specific coverage roles; none is
an automatic replacement. The first release remains useful score-first.
Authorized video and commentary-language availability remain unverified.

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
- Keep user-facing text separate from provider payloads so UI localization can
  be added without coupling the domain to a language.
- Define provider-neutral language tags and optional media capabilities without
  inventing audio tracks that a source has not reported.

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

- Implement the initial provider adapter and normalize provider-specific data
  into SportUI domain types. Include source identity, provider IDs,
  capabilities, and update timestamps at the adapter boundary.
- Show live and upcoming fixtures; add competition, team, and date browsing.
- Populate match score, status/clock, events, lineups, and statistics according
  to provider availability.
- Poll live matches at provider-compliant intervals; handle rate limits,
  partial results, reconnects, and clock/status transitions.
- Cache fixtures and match details locally; display the last successful update
  and distinguish cached data from fresh live data.
- Build one alternative adapter only after Phase 0 confirms a real coverage or
  freshness gap; keep source selection visible and avoid silently merging
  records from different providers.
- Treat provider-reported broadcast/TV-station data as discovery metadata,
  never as a playable URL or proof of stream entitlement.

**Exit criteria:** a user can browse current fixtures and follow a live match;
network failure never silently makes old scores look current.

**Implementation status:** football-data.org v4 remains the default when its
token is configured; OpenLigaDB is automatically selected without that token
and is also available explicitly as `SPORTUI_DATA_PROVIDER=openligadb`, with
configurable league/season. The adapters normalize to shared fixture types,
source-specific cache and preference keys prevent cross-provider mixing, and
OpenLigaDB checks its last-change endpoint for the selected matchday, reloading
the full season only at startup and every six hours.
OpenLigaDB's API does not provide a
confirmed live state here; unfinished matches after kickoff are labeled
`STATUS UNKNOWN`, not `LIVE`. An authenticated football-data.org smoke test
remains outstanding because `FOOTBALL_DATA_TOKEN` is not configured. Lineups
and statistics remain available only when football-data.org includes them under
the user's plan; the OpenLigaDB adapter currently supports fixtures, results,
and goals.

### Phase 3 — Authorized stream playback

**Goal:** connect the match experience to video without coupling it to one data
provider.

- Add a separate media-provider interface that resolves a match to an
  authorized provider page or documented playback action. Prefer the
  broadcaster's official page; do not scrape embeds, extract protected media,
  replay access handshakes, or bypass DRM/403 restrictions.
- Use `mpv` only for a provider-authorized direct source and only where its
  platform, entitlement, and terms permit it. Use IPC only for documented,
  supported controls.
- Model event-specific playback capabilities: browser handoff, direct play,
  available audio languages, subtitle languages, and explicit unavailable or
  region/entitlement states. Unknown metadata stays unknown.
- Let users filter/select Arabic, English, Spanish, or other commentary only
  among tracks confirmed by the authorized provider/player. For browser
  playback, explain that track selection remains in the broadcaster's app.
- Show unavailable, region-restricted, expired, and unsupported stream states
  explicitly, with a way to open the provider directly where possible.
- Keep live match information available while the video is external.

**Exit criteria:** score-only use remains complete, authorized streams can be
launched without claiming SportUI supplies video rights, and audio selection is
available only when real track metadata exists. Unsupported paths/languages
must be explained rather than represented as selectable.

**Implementation status:** the browser-handoff interface and `b` shortcut are
implemented for explicitly configured per-fixture HTTP(S) provider pages.
Invalid URLs and browser-launch errors are reported in the match center; no
link is shown as unavailable. SportUI does not scrape, extract, or play video.
No broadcaster has been identified or verified for this environment, so actual
authorized stream availability and the Phase 3 exit criterion remain
unverified. Region/expiry/format status and commentary tracks cannot be
distinguished without a media provider. Direct-stream/mpv playback and audio
track control are not implemented.

### Phase 4 — Personal matchday features

**Goal:** make SportUI useful between and across matches.

- Persist followed teams, competitions, preferred timezone, and UI settings.
- Persist UI locale and preferred commentary language separately. The
  preference is advisory: only select a track when the active provider offers
  it for that match.
- Add search and filters for teams, competitions, dates, and live status.
- Add a fixture calendar, kickoff countdowns, and optional match reminders.
- Add recent matches and replay resume only where replay metadata is available.
- Add player/team/competition pages and standings when the chosen data provider
  supplies reliable data.

**Exit criteria:** favorites, UI locale, and preferred commentary language
persist across restarts; commentary preference is applied only when a provider
reports a matching track. A user can find matches without relying on the
live-now list.

**Implementation status:** followed teams/competitions, timezone, live-only and
followed-only settings, and scheduled kickoff reminders persist in the existing
per-user SQLite database. Search filters the selected date's matches, date
browsing remains available with kickoff countdowns, and reminders alert in the
TUI at kickoff when that date is loaded. Recent-history/replay resume and
player/team/competition pages remain deferred: the current provider adapter
does not supply the required history or page metadata. UI localization and
commentary-language preferences are not implemented.

### Phase 5 — Reliability, accessibility, and distribution

**Goal:** reach Phaenna/Solus-level finish without importing unrelated features.

- Add setup diagnostics for network/provider configuration and optional `mpv`.
- Cover provider contracts and normalization, source freshness and
  stale-cache behavior, score/status transitions, keyboard flows, language
  fallback, and playback failure paths with focused tests.
- Add safe configuration handling, logs that avoid credentials, and clear
  troubleshooting messages. Keep provider keys, signed URLs, and user stream
  configuration out of logs and diagnostics.
- Package and document installation, provider attribution, configuration, and
  supported platforms, supported locales, provider limitations, and language
  track behavior; add self-update only after the release mechanism is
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
platform limitations. UI localization, audio-track selection, native
installers, self-update, a Windows/macOS/Linux release matrix, and fresh-account
provider validation remain outstanding, so the distribution portion of Phase 5
and its exit criteria are only partially verified.

### Phase 6 — Full-name fixture layout and league/match browser

**Goal:** make it easy to find and select a match without hiding the limits of
the active data source.

- Keep full provider-supplied team names and align score, status, clock, and
  event details in the fixture list. Use a responsive/compact layout instead
  of allowing long names to collide with metadata.
- Provide a competition selector populated from the active provider's supported
  competition catalog, plus date and match-status filters. Where a provider
  cannot enumerate competitions, clearly label its configured league coverage.
- Let the user select a league, then a match, and open the match center from
  the same selection. Do not merge unrelated provider IDs or advertise every
  global league as available.
- Keep loading, empty, unsupported-competition, stale, and provider-error
  states distinct.

**Exit criteria:** a user can browse the competitions actually available from
the selected source, select a fixture, and see full team names and unambiguous
status at both wide and narrow terminal sizes.

**Implementation status:** full team names remain visible, narrower fixture
lists switch to wrapped multi-line rows, and status filters compose with league,
team, search, and followed-only filters. `c` opens the active provider's
competition catalog: football-data.org reports account-accessible competitions,
while OpenLigaDB reports competitions for its configured season and can query a
selected league. Date changes retain the selected competition. Competition
catalog failures are reported separately from fixture availability; provider
coverage is still limited to the configured account or OpenLigaDB season.

### Phase 7 — Authorized match availability and commentary selection

**Goal:** connect a selected fixture to official viewing choices and accurately
show the commentary tracks actually available for that event.

- Add a media-availability adapter independent of football data. Model
  provider page, territory, entitlement, availability status, and supported
  controls as explicit capabilities.
- In the selected-match panel, show authorized options and explain unavailable,
  unknown, region-restricted, or entitlement-restricted states without
  presenting a data-provider TV listing as a playable stream.
- Show an Arabic, English, Spanish, or other language choice only when an
  authorized provider or controllable player reports that track for the
  selected match. Keep UI locale, commentary language, and captions separate.
- On a browser handoff, open the official provider and state that audio choice
  remains in that provider's player. Persist a preferred language only as a
  preference; never imply that it creates or guarantees a track.

**Exit criteria:** match selection can show a verified official viewing path
and only the actual track choices exposed by that path. If no provider is
verified, the match remains usable in score-only mode and the UI says why.

**Implementation status:** the match center now distinguishes score-only mode
from a configured provider-page handoff, and clearly says that commentary
selection stays in the external player. Users can persist an Arabic, English,
or Spanish commentary preference, displayed separately from actual track
availability; no languages are presented as confirmed tracks. No broadcaster,
availability/track metadata provider, or target territory has been verified,
so event-specific viewing choices and the phase exit criteria remain blocked
on selecting a real authorized integration.

### Phase 8 — Authorized `mpv` playback and core picture/audio controls

**Goal:** give the TUI useful playback controls and simple, reversible quality
adjustments when the chosen authorized source permits direct playback.

- Start `mpv` only for documented, authorized direct sources. Use a
  user-private local IPC endpoint (never a network-exposed control socket),
  validate player availability, and report launch/connection failures.
- Separate player transport controls and reported audio-track selection from
  fixture state. Preserve the broadcaster/browser path when direct playback
  is unsupported.
- Add neutral-by-default picture controls for brightness, contrast, saturation,
  gamma, hue, and sharpness, with bounds, football-suited presets, and
  one-step reset. Show unsupported controls when the selected video output
  cannot apply them.
- Add a flat 10-band EQ plus a small set of commentary-oriented presets such as
  Flat and Voice Clarity. Keep EQ separate from track language, use safe gains,
  and provide an immediate reset to avoid clipping or unintentionally changing
  the broadcast mix.
- Persist user settings locally, but do not modify the source stream or claim
  that a browser handoff uses SportUI's picture/audio settings.

**Exit criteria:** an authorized test stream can be launched, controlled, and
returned from without blocking the TUI; neutral settings preserve the source,
and changes/reset apply only to supported player controls.

**Implementation status:** not started. Phase 7 has no selected/verified
authorized direct-play source, and no rights-cleared test stream is configured.
Without that prerequisite, an `mpv` IPC session and picture/audio controls
cannot be validated against a permitted source; browser handoff remains the
only viewing action.

### Phase 9 — Upscaling, optional processing, and performance profiles

**Goal:** offer useful scaling and optional enhancement without sacrificing
live responsiveness or presenting synthetic detail as source quality.

- Begin with `mpv`'s built-in scaler choices (for example Spline36 and EWA
  Lanczos variants); expose a clear Original/Neutral option and keep the
  default appropriate to the source and display. Scaling cannot restore detail
  that is absent from the source.
- Evaluate debanding and other supported low-cost filters against licensed or
  otherwise rights-cleared sports samples. Expose them as optional controls
  with visible player/hardware compatibility.
- Consider shader/AI upscalers only after checking model/shader licensing,
  platform support, visual artifacts, latency, and measured GPU requirements.
  Do not ship animation-specific profiles as football defaults.
- Keep frame interpolation off by default for live matches; evaluate it only
  as an explicit opt-in because it may add delay and motion artifacts.
- Provide Efficient, Balanced, and Quality profiles that state their tradeoffs.
  Monitor player-reported dropped frames and resource use where possible, and
  offer a fast reset/fallback to neutral settings.
- Test short authorized clips at common input/display resolutions, HDR/SDR
  states where supported, and with multiple audio tracks. Measure startup,
  live latency, dropped frames, CPU/GPU load, and audio clipping.

**Exit criteria:** enhancements are optional and reversible; unsupported
filters degrade gracefully; default live playback remains low-latency; and
profiles are documented with measured device requirements rather than
promised picture improvements.

**Implementation status:** not started. Phase 9 depends on Phase 8's working
`mpv` integration and rights-cleared test media, neither of which is available.
Scaler/filter compatibility, live latency, and performance profiles cannot be
implemented responsibly or measured until that playback baseline exists.

## Recommended implementation boundaries

```text
src/
  app/                 event loop, app state, commands/messages
  domain/              provider-independent football types
  providers/football/  one adapter per verified football-data source
  providers/media/     authorized match availability and track metadata
  storage/             SQLite cache and local preferences
  playback/            browser handoff; optional authorized mpv + IPC
  ui/                  home, fixtures, match center, settings, help, locales
```

Keep the first release to one football data provider and one authorized
playback path. Avoid putting provider JSON directly into UI state; adapters
should normalize data, retain source identity, and surface provider
limitations explicitly. Audio languages are capabilities reported per event,
not global promises.

## Defer or exclude

- YouTube/Google account sync, Shorts, creator feeds, comments and voting.
- SponsorBlock; ad segments in a sports stream are not equivalent to skippable
  creator-video segments.
- Karaoke, music library, and standalone subtitle authoring/tooling.
- Always-on, high-cost shader/upscaling and frame-interpolation pipelines; these
  remain optional experiments, not part of the default live-sports path.
- Offline downloads unless the authorized provider explicitly supports them.
- Multi-sport abstraction until football is working end to end.
- Embedded terminal video until external playback and match controls are stable.
- Unofficial resolver services, scraped embed extraction, request-header
  workarounds, or DRM/authentication bypass.
- Promising Arabic/English/Spanish commentary unless a rights-cleared provider
  actually supplies those tracks for the user's event and territory.

## MVP definition

The MVP is complete when a user can open SportUI, see live and upcoming football
fixtures, follow a match's score/events with freshness clearly indicated, and
launch an authorized stream when supported. If an authorized provider exposes
multiple commentary tracks, the user can identify and select the available
language; otherwise SportUI explains the limitation and leaves the choice to
the provider app. It must remain useful without video and must not
misrepresent unavailable, stale, or unsupported capabilities.
