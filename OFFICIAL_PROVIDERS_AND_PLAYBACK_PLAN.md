# Official Viewing Providers and Playback Controls

**Status:** phases 1–3 availability handling implemented. SportUI has a typed
curated catalog of official pages, explicit region selection, browser handoff,
and freshness-aware event-listing resolution. No match-specific listing is
currently verified or loaded. Phase 4 is gated: no provider has an established
official MPV-compatible playback route and permission.

The initial catalog intentionally contains only provider landing pages. Their
event availability, territories, access terms, and competition coverage are
unknown; a page's verification date is not a match-rights verification date.
Phase 0 still needs a selected market before those claims can be curated.

## Goal

Help a user find an official way to watch a selected match, make access
requirements clear, and provide live picture/audio tuning only when SportUI
controls an authorized playback session.

“No API key” is not the same as “free”, “no account”, or “available in every
country”. Consumer streaming services may use a normal account, subscription,
pay-per-view purchase, regional licensing, or DRM without requiring a developer
API key. SportUI must never imply that every live match has a free stream.

## Current distinction

SportUI has three separate concerns:

1. **Match data:** fixtures, scores, events, and status. OpenLigaDB works
   without a developer key but has limited community-maintained coverage.
   football-data.org and API-Football require user-provided API keys for their
   supported endpoints.
2. **Viewing availability:** which official websites or broadcasters list a
   match, in which region, and under what access terms. A `LIVE` score does not
   establish that a stream exists.
3. **Playback:** the service that actually renders video and audio. SportUI
   currently opens a configured provider page in the system browser; it does
   not start mpv or control that browser's player.

Solus is a different architecture: its README describes `ani-cli` as a search
and playback source, and its player module orchestrates mpv/libmpv. That
explains its no-developer-key experience, but it does not mean those sources
are official sports broadcasters or that a sports equivalent can legally
provide all matches. SportUI should borrow the player-control architecture,
not scrape third-party streaming pages or extract protected streams.

## Provider candidates

These are candidates for a **curated official-link catalog**, not promises of
coverage. Verify the exact match, country, access terms, and current rights
before marking an option free or available.

| Candidate | Likely access | What SportUI may offer | Important limits |
| --- | --- | --- | --- |
| [UEFA.tv](https://www.uefa.tv/) | Free registration for selected content | Open the official competition/event page | UEFA.tv says it streams selected competitions; it is not a universal source for every senior club match. Territory and event availability vary. |
| [FIFA+](https://www.fifa.com/en) | Selected free football content; account/territory may apply | Link to an official event or live page when verified | Live selection and country rights change. Do not promise a specific match without checking its current listing. |
| [OneFootball TV](https://tv.onefootball.com/en) | Selected live content; free/paid terms vary by market | Open the official TV/event page | Match rights, price, and availability are territory-specific. |
| National federation and league sites/apps | Often selected youth, women's, lower-division, or cup matches | Open the official match page or official stream | Each organization has separate terms and coverage; some require a free account. |
| Club sites and verified club YouTube channels | Occasional friendlies, academy, women's, or reserve matches | Open the club's official page/channel | A club stream is not evidence that the first team’s league match is available. |
| Local public-service broadcasters (for example BBC iPlayer/ITVX in the UK) | Some rights are free to viewers in the broadcaster's market | Open the official broadcaster event page | Region, account, TV-licence, and competition rights restrictions apply. |
| Licensed subscription broadcasters (for example DAZN, beIN SPORTS, Sky, or ESPN where they hold rights) | Subscription or pay-per-view | Open the user’s official provider page | No developer API key may be needed, but a paid entitlement usually is. Do not label these free. |

The list should be enabled per market only after checking a provider's own
schedule and terms. Ask users to select a country/region explicitly; do not
infer it from IP address, locale, team, or language. A provider with no public
availability API can still be a browser link, but it must be labelled
**provider page**, not **confirmed stream**.

### Access labels

Use explicit labels rather than a single “free” badge:

- **Free** — the exact match is listed as free in the selected territory.
- **Free account** — a consumer login is required, with no paid entitlement
  stated for that event.
- **Subscription / PPV** — payment or an existing broadcaster entitlement is
  required.
- **Territory-limited** — availability depends on the viewer's location.
- **Provider page** — official site found, but exact match availability or
  access terms are not confirmed.
- **Unknown** — no verified source; never imply that no stream exists.

“No API key” describes only the integration method. The browser may still need
the user's own login, subscription, or regional access. SportUI must not store
broadcaster passwords, cookies, DRM licenses, or account tokens.

## Provider registry and matching model

Keep the provider catalog separate from fixture and playback data. Each
curated entry should record:

```text
provider_id
display_name
official_domain
territories[]                 # explicit ISO country codes
competitions[]                # verified competition identifiers/names
access_model                  # free | free_account | subscription | ppv | unknown
account_required
official_schedule_url
match_url_template            # only if documented/verified by the provider
match_url_evidence_url
playback_mode                 # browser_only | authorized_mpv | not_verified
direct_play_evidence_url      # required before authorized_mpv
last_verified_at
review_expires_at
evidence_url
terms_url
```

Only add a match-specific URL when the provider exposes it through a documented
official API/feed or a curated mapping that has been manually verified. Do not
invent a URL from a fixture ID or scrape private website endpoints. Catalog
records should expire or be re-verified so old rights information is not
presented as current.

### Matchday provider picker sketch

```text
┌ WATCH OPTIONS · Arsenal vs Example FC · 20:00 UTC ───────────────────┐
│ Region: United Kingdom                  Match status: LIVE           │
│                                                                       │
│ UEFA.tv             Provider page · free account · verified today    │
│ OneFootball TV      Provider page · rights vary by event              │
│ Local broadcaster   Subscription · official event page               │
│                                                                       │
│ [Enter] Open official page   [r] Refresh availability   [Esc] Back   │
│ No source verified? Continue with scores; availability is not inferred│
└───────────────────────────────────────────────────────────────────────┘
```

The picker must distinguish **confirmed event listing** from **provider
homepage**, show the selected region and last verification date, and remain
useful when there are no viewing options. Browser handoff should explain that
the user completes sign-in or entitlement checks on the provider's site.

## Authorized MPV playback and enhancement controls

Browser handoff and MPV playback are different routes:

- **Browser-only provider:** open the official website. SportUI cannot apply
  EQ or upscaling to the browser or its protected player.
- **Authorized MPV provider:** launch mpv only when the provider explicitly
  allows a direct playback URL or supplies a supported integration. Do not
  extract hidden HLS/DASH URLs, reuse browser cookies, bypass DRM, or defeat
  geo/entitlement checks.

MPV controls should be exposed only while SportUI owns a live, controllable
MPV process. Use a private per-user IPC endpoint (Unix socket or Windows named
pipe), validate the process lifecycle, and close it when the session ends.
If MPV is missing, the endpoint fails, or the source is browser-only, disable
the controls and say why. Merely detecting mpv on `PATH` is not a playback
session.

### Playback Studio sketch

```text
┌ PLAYBACK STUDIO · Authorized MPV session ────────────────────────────┐
│ Provider: Official event · 720p · audio: English                     │
│                                                                       │
│ PICTURE                         AUDIO                                 │
│ Brightness  ─────●────          Preset: Commentary                    │
│ Contrast    ─────●────          10-band EQ: [flat / speech / custom]  │
│ Saturation  ─────●────          Preamp      ─────●────                 │
│ Gamma       ─────●────                                                │
│                                                                       │
│ Upscaler: Auto  ▾     Deband: Off  ▾     [Reset to neutral]           │
│ [Enter] Apply live   [p] Presets   [Esc] Close                        │
└───────────────────────────────────────────────────────────────────────┘
```

Start with neutral picture/audio and the player's built-in scaler. Add a few
tested profiles before exposing low-level controls: **Neutral**, **Sharper**,
**Low-light**, and **Commentary**. Avoid anime-specific shader chains,
aggressive sharpening, and frame interpolation as sports defaults. Every
setting must be reversible immediately and must not change provider
entitlement, stream URL, or audio-language claims.

## Phased implementation

### Phase 0 — Choose markets and provider acceptance rules

- Pick the first target country/region(s); rights catalogs cannot be accurate
  without a declared market.
- Verify candidate providers from the table against their current official
  schedule, terms, account requirements, and territory restrictions.
- Define the distinction between an official provider page, a confirmed event,
  and an authorized direct playback source.
- **Exit:** a small allowlist has evidence URLs and explicit access labels;
  unsupported or uncertain sources remain **Unknown**.

### Phase 1 — Build the curated provider registry

- Add typed provider/access/availability records separate from fixture and
  score providers.
- Add validation for HTTPS official domains, territory codes, verification
  dates, and allowed playback modes. Require an official terms link before
  recording any access or account-required claim; require official evidence
  for match URL templates and direct MPV support. Unknown candidate pages may
  omit terms links.
- Keep secrets out of the registry; do not add arbitrary resolver URLs or
  undocumented endpoints.
- **Implemented:** `src/providers/viewing.rs` separates access model, event
  availability, playback mode, region/competition coverage, and evidence.
  Catalog validation rejects non-HTTPS/non-official URLs, malformed country
  codes, unsupported match templates, confirmed-event claims, and access
  claims without terms links.
- **Exit:** fixture identity, official links, access labels, and playback
  capabilities cannot be conflated in types or tests.

### Phase 2 — Integrate no-key official viewing pages

- Start with a small, manually verified set such as UEFA.tv, FIFA+, and
  OneFootball TV, plus official federation/club pages for the selected market.
- Connect provider entries to competitions and, where possible, exact
  match-event pages. Fall back to an official provider homepage rather than
  fabricating a URL.
- Add the region selector and the Watch Options panel above. Preserve the
  current browser handoff as the safe fallback.
- **Implemented:** the match center's Watch Options panel links to UEFA.tv and
  OneFootball's official homepage with no SportUI key. Users may enter a
  country code explicitly; the selection persists. Every entry is labelled
  as a provider page with unknown access and unverified event/territory
  availability. No match URL is fabricated.
- **Exit:** a selected market and event-level official listings must still be
  verified before any access, payment, or territory claim can replace
  **Unknown**.

### Phase 3 — Verify availability and keep the catalog fresh

- Prefer documented provider schedules or public official APIs. If none
  exists, use a curated page link and label it unconfirmed.
- Store `last_verified_at`, evidence, and expiry for availability claims.
- Add clear states for confirmed event page, provider page, stale listing, and
  no verified option. Never derive video availability from `LIVE` status.
- **Implemented:** availability records carry a source-independent match
  identity, explicit territory, access/account labels, official event/evidence
  and terms URLs, verification time, and expiry. Resolution prefers an exact
  territory record, reports region mismatch and expiry, and does not infer a
  listing from live score state. Catalog/event records require official HTTPS
  URLs; event records expire within 30 days. Exact event pages open only while
  their listing is current and the selected region matches; otherwise the
  official provider homepage is the fallback. Provider-page review dates also
  expire within 30 days and appear in Watch Options.
- **Still needed:** populate records from a documented official schedule API
  or manually verified event mappings for a chosen market. The current record
  set is empty because no target market or event-level source has been
  verified; the UI correctly says **Region not selected** or
  **No verified event listing** rather than inventing availability.
- **Exit:** tests cover missing, expired, region-mismatched, and
  account/subscription-restricted listings; an official event data source and
  target market remain required before event claims can be published.

### Phase 4 — Add the authorized MPV session

- Implement one provider integration only after confirming its terms permit a
  direct MPV-compatible playback route.
- Launch mpv in an external window, supervise its process, and communicate
  through a private local IPC socket/named pipe. Do not embed video in the TUI.
- Keep browser-only providers browser-only; never scrape or extract a stream
  to make them work in mpv.
- **Blocked by rights/integration evidence:** the current catalog is
  browser-only and has no confirmed direct-play URL or provider terms
  authorizing MPV. No player process or stream URL handling has been added;
  connecting MPV to these pages would require undocumented extraction or
  entitlement workarounds, which is out of scope.
- **Implemented gate:** a catalog entry cannot claim `authorized_mpv` without
  official direct-play evidence; browser links remain browser-only.
- **Next gate:** add one provider only after its official documentation and
  terms explicitly permit a direct MPV-compatible route. Then implement
  process ownership, private IPC, disconnect/shutdown handling, and
  platform-specific start/stop tests.
- **Exit:** start, stop, disconnect, unavailable-mpv, and unauthorized-source
  cases are tested on supported OSes; playback remains optional.

### Phase 5 — Add live image/audio/upscaling controls

- Implement Playback Studio only for an active authorized MPV session.
- Add tested picture adjustments, commentary-friendly audio presets/EQ, and
  conservative built-in scaler choices. Apply changes live through MPV IPC.
- Persist neutral defaults and user presets separately from match/provider
  credentials. Offer one-action reset.
- Update Help to distinguish supported MPV controls from browser handoff.
- **Blocked by phase 4:** there is no authorized app-owned MPV playback
  session to control. MPV being installed on a development machine is only a
  binary-availability check; it does not establish a permitted source or
  active playback. Do not expose inert EQ/upscaling controls or claim they
  affect browser playback.
- **Exit:** controls demonstrably change the running MPV session, return to
  neutral values, and are hidden/disabled when there is no controllable player.

### Phase 6 — Provider and platform validation

- Test every catalog entry in its listed territory and confirm its labels
  against the provider's current event page and terms.
- Test authorized MPV control on Linux, macOS, and Windows, including missing
  MPV, unsupported drivers, low resolution, audio-only/commentary track
  selection, reconnect, and app shutdown.
- Verify no provider credentials, browser cookies, or private stream URLs are
  logged, cached, or included in diagnostics.
- **Validated 2026-12-12:** the two catalogued official landing pages
  (`https://www.uefa.tv/` and `https://onefootball.com/en/home`) returned HTTP
  200. Catalog and listing validation reject non-HTTPS/foreign-host URLs and
  embedded credentials; the test suite covers expiry, region mismatch, access
  labels, and that LIVE status does not establish a viewing listing.
- **Blocked for full validation:** no event listings or authorized MPV
  integration are currently in the catalog, and the target market is
  undecided. The only verified behavior is browser handoff to official
  provider pages with availability clearly marked unknown. This host's Linux
  checks do not substitute for Windows/macOS browser or MPV session testing.
- **Exit:** publish only the providers and controls that pass rights, quality,
  and platform checks; document market-specific limitations.

## Explicit non-goals

- A worldwide promise of free live football or full-match access to every
  league.
- Scraping unofficial streaming sites, redistributing streams, extracting
  hidden manifests, reusing browser sessions, bypassing DRM, or evading
  regional restrictions.
- Showing working EQ/upscaling controls for browser playback or a stopped/
  unavailable MPV process.
- Treating a provider's public marketing page as proof that a particular match
  is currently available free in the user's region.

## References

- [Solus README](https://github.com/abdullah-binmadhi/Solus#what-you-get)
- [Solus MPV player integration](https://github.com/abdullah-binmadhi/Solus/blob/main/src/api/player.rs)
- [UEFA.tv](https://www.uefa.tv/) — official page advertises free registration
  and live streaming for selected competitions.
- [FIFA+](https://www.fifa.com/en) — verify current event and territory
  availability before integration.
- [OneFootball TV](https://tv.onefootball.com/en) — official viewing portal;
  match availability and terms vary.
- [mpv manual](https://mpv.io/manual/master/)
- [mpv JSON IPC](https://mpv.io/manual/master/#json-ipc)
- Existing SportUI provider/playback constraints:
  [`IMPLEMENTATION_PLAN.md`](IMPLEMENTATION_PLAN.md)
  and [`README.md`](README.md).
