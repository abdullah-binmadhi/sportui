# SportUI

A keyboard-first football matchday TUI. SportUI automatically uses
football-data.org v4 when its token is configured; otherwise it uses
OpenLigaDB's community Bundesliga data. Select demo fixtures explicitly with
`SPORTUI_DATA_PROVIDER=demo`. The match center includes official provider-page
links, but no match-specific broadcast availability or direct video playback
is confirmed.

The investigation and phased plan for all-league live-match detection is in
[`LIVE_MATCH_DETECTION_PLAN.md`](LIVE_MATCH_DETECTION_PLAN.md).
The focused plan for official viewing sources and authorized MPV controls is
[`OFFICIAL_PROVIDERS_AND_PLAYBACK_PLAN.md`](OFFICIAL_PROVIDERS_AND_PLAYBACK_PLAN.md).

## Install and run

The release pipeline publishes prebuilt binaries on the
[GitHub Releases page](https://github.com/abdullah-binmadhi/sportui/releases)
for Linux x86_64, macOS Apple Silicon, and Windows x86_64. Stable releases use
versioned `vMAJOR.MINOR.PATCH` tags; the `rolling` prerelease tracks successful
builds from `main` and is intended for testers. Verify a downloaded asset with
the `SHA256SUMS.txt` file attached to its release before running it. The
installers below select only the matching platform binary and verify its
SHA-256 digest before copying it into a per-user SportUI-owned directory.
Stable is selected by default; rolling is opt-in. Re-running an installer
upgrades only a copy previously marked as installed by that installer. It
refuses to replace an existing command or unowned files; update package-manager
installations with their package manager instead.

Linux x86_64 with glibc (release binaries are built on Ubuntu 22.04; requires
`curl`, Python 3, and `sha256sum`):

```sh
curl --fail --location --output install-linux.sh \
  https://raw.githubusercontent.com/abdullah-binmadhi/sportui/main/scripts/install-linux.sh
curl --fail --location --output install_marker.py \
  https://raw.githubusercontent.com/abdullah-binmadhi/sportui/main/scripts/install_marker.py
bash install-linux.sh
# Testers can opt into rolling:
bash install-linux.sh --channel rolling
```

The binary is installed under `~/.local/opt/sportui` with a command link in
`~/.local/bin`; add that directory to `PATH` if needed. macOS Apple Silicon
uses the corresponding installer (requires `curl`, Python 3, and `shasum`):

```sh
curl --fail --location --output install-macos.sh \
  https://raw.githubusercontent.com/abdullah-binmadhi/sportui/main/scripts/install-macos.sh
curl --fail --location --output install_marker.py \
  https://raw.githubusercontent.com/abdullah-binmadhi/sportui/main/scripts/install_marker.py
bash install-macos.sh
# Optional rolling channel:
bash install-macos.sh --channel rolling
```

macOS installs under `~/.local/opt/sportui` and links the command from
`~/.local/bin`. Release binaries are not signed or notarized; do not bypass
macOS security warnings. Windows x86_64 (PowerShell):

```powershell
Invoke-WebRequest -Uri https://raw.githubusercontent.com/abdullah-binmadhi/sportui/main/scripts/install-windows.ps1 -OutFile install-windows.ps1
.\install-windows.ps1
# Optional rolling channel:
.\install-windows.ps1 -Channel rolling
```

Windows installs under `%LOCALAPPDATA%\Programs\SportUI`; add that directory
to your user `PATH` or run `sportui-windows-x86_64.exe` directly. Close the app
before upgrading. To uninstall an installer-managed copy, remove the
`~/.local/opt/sportui` directory and `~/.local/bin/sportui` link on Linux/macOS,
or `%LOCALAPPDATA%\Programs\SportUI` on Windows. The installer does not manage
source builds or third-party package-manager installations.

SportUI can discover releases from its update settings (`U`) or by pressing
`u` for a manual check. Stable is the default channel; rolling is opt-in.
Startup checks are asynchronous and can be disabled. Choose Off, Notify, or
Ask before install. When a release is found, the update panel requires an
explicit Enter confirmation before downloading. SportUI selects only its exact
official GitHub Release asset for the current supported target, verifies the
release SHA-256 manifest and executable format, stages beside the installed
binary, and retains a rollback copy through the first restart. Downloads can
be cancelled and failed attempts retried. Press `x` in Update Settings to skip
the offered version for its channel; this is persisted and does not disable
checks. Rolling builds are never installed automatically, even when selected
as the channel.

In-app updates are supported only for binaries installed by SportUI's
per-user installers on Linux x86_64, macOS Apple Silicon, and Windows x86_64.
Source builds and package-manager installations can discover releases, but
must be updated using their original build or package manager. Restart is
explicit; Windows uses a helper process to replace the running executable
after it exits and restore the previous file if the new process fails its
first-launch check. Current version/channel, last check, and errors appear in
Update Settings. Release notes are shown after a successful restart and remain
available with `W`. No update telemetry is sent. See
[`RELEASE_OPERATIONS.md`](RELEASE_OPERATIONS.md) for staged rollout and recovery
instructions.

To build from source, install a Rust stable toolchain with Cargo:

```sh
cargo build --release
./target/release/sportui
```

On Windows, run `target\release\sportui.exe`. A terminal with keyboard input
support is required. `sportui --version` prints the package version and, for
release binaries, the release channel, commit, build date, and platform target.
Source builds report unavailable build metadata as unknown.

Run setup diagnostics before first use:

```sh
cargo run -- --diagnose
# or, after building:
./target/release/sportui --diagnose
```

Diagnostics check provider configuration/connectivity, configured page URL
syntax, the platform browser launcher, and whether `mpv` is on `PATH`. With a
football-data.org token configured, the provider check makes one authenticated
request and may count against the account quota. The app also requests the
provider's competition catalog at startup, in addition to fixture requests.
With `API_FOOTBALL_KEY` configured, diagnostics also requests the global live
fixtures endpoint once and may count against that account's quota.
OpenLigaDB diagnostics checks
the configured league and fetches today's fixtures (including an initial
season request). `mpv` is optional and its availability is diagnostic only;
SportUI does not invoke it or play video.

## Data provider configuration

With no settings, SportUI uses OpenLigaDB. If `FOOTBALL_DATA_TOKEN` is present,
football-data.org is selected automatically. Create your own token, review its
current plan, coverage, quota, attribution, caching, and usage terms, then set
it in the environment:

```sh
export FOOTBALL_DATA_TOKEN='your-token'
cargo run
```

PowerShell:

```powershell
$env:FOOTBALL_DATA_TOKEN = 'your-token'
cargo run
```

To explicitly select it:

```sh
export SPORTUI_DATA_PROVIDER=football-data
```

The football-data.org adapter requests all matches for the selected date and
lists competitions exposed by its catalog endpoint for your account plan. Use
`c` in SportUI to filter the fixture list to one catalog entry. Its free plan
may have limited competitions and delayed scores, while live-score access
depends on the current plan.

The token is read from the process environment only; it is not written to the
SQLite cache or printed by diagnostics. Do not paste it into issue reports,
screenshots, shell history, or source control. Use your operating system's
secret/environment management for persistent configuration. SportUI identifies
football-data.org as the data source in the UI. No permission to redistribute
provider data is implied; verify the terms for your own plan and use.

### Account-wide confirmed live feed

The Home screen can use API-Football's global `fixtures?live=all` endpoint
independently of the selected schedule provider and competition. Configure an
API-Sports/API-Football key in the process environment:

```sh
export API_FOOTBALL_KEY='your-api-football-key'
cargo run
```

PowerShell:

```powershell
$env:API_FOOTBALL_KEY = 'your-api-football-key'
cargo run
```

The key is sent in an HTTP header and is never placed in a URL, cache, or
diagnostic output. The live feed polls every 15 minutes by default to limit
quota use; check the current allowance and terms on your account before
enabling it. A 429 response honors `Retry-After` when supplied. API-Football
returns only the fixtures visible to that account, so an empty result or a
successful request does not prove complete coverage of every SportUI league.
The UI reports this limitation and marks retained results stale after an
error, removing their LIVE status until a successful refresh. A successful
snapshot is saved locally and can be restored as stale after restart for up to
30 minutes; stale records expire after that. Transient errors use capped
exponential backoff with jitter. The existing schedule provider and its
fixture list remain separate. `--diagnose` performs one authenticated live
request when this key is configured.

To select OpenLigaDB explicitly, or override its default first Bundesliga
(`bl1`) and current season:

```sh
export SPORTUI_DATA_PROVIDER=openligadb
export OPENLIGADB_LEAGUE=bl1
export OPENLIGADB_SEASON=2026
cargo run
```

OpenLigaDB is community-maintained and its data is published under ODbL 1.0.
Review its current usage terms and attribution/share-alike obligations before
redistribution. The adapter reloads the configured season at startup and every
six hours to discover schedule changes, and checks the selected matchday's
last-change timestamp before refetching that matchday.
SportUI loads the available OpenLigaDB competition catalog for the configured
season; use `c` to select a league. The selected competition is saved as the
next launch default. The default league and season are `bl1` and the current
season start year. Set `OPENLIGADB_LEAGUE` or `OPENLIGADB_SEASON` to change
those startup defaults. Its picker includes catalog entries identified as
football or women's football and omits other sports and test/friendly entries.
OpenLigaDB does not provide a confirmed live-match state in this adapter, so an
unfinished match after kickoff is shown as `STATUS UNKNOWN`, not `LIVE`.
Use `SPORTUI_DATA_PROVIDER=demo` if you want the illustrative fixtures instead.

SportUI caches normalized fixtures separately by provider, selected league,
season, and date; provider-ID-based preferences are isolated by configured
provider, while the selected viewing region is shared. Data is stored in the
operating system's per-user application data directory. Network failures
retain the last successful snapshot for that source and mark it as cached
rather than fresh. Providers are never silently merged.

## Optional broadcaster handoff

SportUI does not provide video or verify broadcast rights. If you have an authorized official match page, configure its URL using the
football-data.org fixture ID:

```sh
export SPORTUI_STREAM_URL_12345='https://official-broadcaster.example/match'
```

In the match center, press `b` to open that configured page in your system
browser, or `w` to open the curated official provider-page picker. The picker
currently links to UEFA.tv and OneFootball's official homepage; enter a
two-letter region code with `r` if desired. The pages are not match-specific,
and their event availability, territory rights, access terms, and competition
coverage are explicitly unverified. This catalog requires no SportUI
developer API key; the provider may still require an account or payment.
Press `g` in the match center to cycle an optional Arabic, English, or Spanish
commentary preference; this is only a preference, not evidence that a track
exists. When a provider page is opened, commentary selection remains in that
provider's player. SportUI currently has no media-availability or
commentary-track metadata integration.
Only HTTP(S) pages without embedded credentials are accepted. Do not put
secrets in URLs. Configuration errors and diagnostics hide URL values. SportUI
does not verify broadcast rights, supply video, scrape pages, extract streams,
bypass DRM, or start a player.
There are no in-app picture EQ, audio EQ, or upscaling controls or popups:
configured pages open in the browser, and mpv is only checked by diagnostics.

## Matchday preferences

Followed teams, competitions, kickoff reminders, timezone, and live/followed-only
filters are stored in the per-user SQLite database. The selected competition,
date, team, and status filter are restored on the next launch. Press `S` for
searchable Settings, including provider setup/status, update status, matchday
defaults, timezone, and compact display. Choose **Reset filters** to clear
competition, team, status, live-only, followed-only, and search filters without
removing favorites or reminders. The Settings inspector reports only whether
provider keys are configured; it never displays or stores their values.

The Settings panel includes a concise first-run checklist for provider
selection and credentials, cache freshness, account-wide live setup, and Help.
Provider diagnostics remain on-demand (`sportui --diagnose`) because they can
consume provider quota. Search and fixture browsing are available across the
selected date. Reminders alert inside SportUI at kickoff while that fixture
date is loaded.

## Controls

- On Home, `↑` / `↓` or `j` / `k` select global live-feed matches when
  configured; `f` switches to the schedule fixture list.
- `↑` / `↓` or `j` / `k`: select a match in Fixtures
- `Enter`: open the match center; `Esc`: return
- `h` / `1`: Home; `f` / `2`: Fixtures
- `c`: open the provider competition catalog; `t`: cycle team filters
- `s`: cycle All / Live / Scheduled / Finished / Other status filters
- `[` / `]`: previous / next UTC date
- `/`: search teams and competitions; Enter applies, Esc cancels
- `y` / `Y`: follow or unfollow the selected home / away team
- `C`: follow or unfollow the selected competition
- `o`: toggle followed-only fixtures; `l`: toggle live-only fixtures
- `z`: toggle local / UTC kickoff times
- `g` (match center): cycle commentary-language preference (Arabic, English, Spanish, none)
- `m`: set or remove a reminder for a scheduled match
- `v`: switch between match events and lineups
- `b`: open the configured official provider page in the system browser
- `d`: cycle through demo freshness/error states (mock mode only)
- `r`: refresh the selected date
- `S`: searchable Settings; `U`: update settings; `u`: check releases
- `W`: review latest release notes
- `?`: help; `q`: quit
- Mouse wheel selects a match; left click opens the selected match

## Troubleshooting and platform notes

- **Demo fixtures appear:** select `SPORTUI_DATA_PROVIDER=openligadb`, or unset
  `SPORTUI_DATA_PROVIDER` to restore automatic provider selection, then run
  `cargo run -- --diagnose`. Demo fixtures are illustrative, not live data.
- **Token rejected / HTTP 401 or 403:** verify the token and that its current
  provider plan allows the requested endpoint and date.
- **Rate limited / HTTP 429:** wait for the provider quota window to reset;
  diagnostics and refreshes can use API quota.
- **Network request failed:** check internet access, DNS, proxy/firewall rules,
  and system TLS certificates. Existing cached fixtures remain marked as
  cached.
- **Browser handoff fails:** install the platform launcher (`xdg-open` on
  Linux, `open` on macOS, or `rundll32.exe` on Windows) and verify it is on
  `PATH`. A launcher being present does not guarantee a browser is configured.
- **mpv is absent:** no action is required. It is not used by SportUI.

The browser handoff and self-update helper are implemented for Linux x86_64,
macOS Apple Silicon, and Windows x86_64 installer targets. Native updater
smoke tests on those supported targets remain outstanding; this development
host is Linux aarch64, which is outside the release matrix. Release binaries
are unsigned and not notarized on macOS. Other platforms may run the score UI
where Rust/Crossterm supports them, but browser handoff and automatic updates
are unsupported there. An authorized video playback path is also out of scope.

Match events, lineups, and statistics are displayed when the selected provider
plan supplies them. The app remains useful without video; streams require a
separate authorized integration.
