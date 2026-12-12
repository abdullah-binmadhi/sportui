# SportUI release operations

## Rolling validation

Every successful `main` build publishes the `rolling` prerelease after all
three native build jobs pass. Before creating a stable tag:

1. Confirm the latest `Build and publish releases` workflow succeeded for the
   intended commit and all target artifacts are present.
2. Download `SHA256SUMS.txt` and every asset from the `rolling` release; verify
   each digest before running an installer.
3. After publishing, CI runs each platform installer on a fresh native runner,
   verifies the downloaded checksum, and checks `sportui --version` for the
   expected target, commit, and channel.
4. On Linux x86_64, macOS Apple Silicon, and Windows x86_64, also check the
   explicit update confirmation, restart, and “What's New” flow from the
   previous release. CI install smoke tests verify first install, not this
   in-app upgrade path.
5. Do not publish a stable release until supported-target install/update checks
   have passed. Native executable smoke tests run before artifact upload;
   checksum-verified installer smoke tests run after publication.

The first rolling release is published and its native install smoke tests
passed, but there is no previous stable release. Exercise the rolling-to-
rolling in-app update on each supported platform before tagging the first
stable release.

## Stable release

- Update `Cargo.toml` to the intended `MAJOR.MINOR.PATCH` and add a matching
  `## [MAJOR.MINOR.PATCH]` entry to `CHANGELOG.md`.
- Push the reviewed commit to `main` and wait for its complete rolling build.
- Create a `vMAJOR.MINOR.PATCH` tag at the reviewed commit only after the
  rolling validation above passes. The release workflow checks that the tag
  matches the package version and commit and refuses to replace an existing
  stable release.
- Enable GitHub immutable-release protection when available. Do not use a
  moving tag or clobber assets for stable releases.

## Retraction and recovery

- **Bad rolling build:** switch update checks off in Settings while investigating.
  Correct or revert the change on `main`; the next successful build advances
  the rolling tag and assets. Do not point the tag at a partially built run.
- **Bad stable build:** never overwrite or repoint the published version. Ship
  a corrected higher patch version with accurate release notes. If a release
  is unsafe to leave discoverable, repository maintainers should use GitHub's
  supported release retraction controls, subject to immutable-release policy.
- Users can press `x` in Update Settings to skip one offered version while
  keeping checks enabled, or set update mode to Off to disable startup checks.
- Preserve the failed commit, logs, checksum manifest, and release notes for
  diagnosis. Tell users which version to install and how to switch update
  checks off while a correction is prepared.

SportUI sends no usage telemetry. Release validation and rollback depend only
on CI results, release assets, checksums, and explicit local user actions.
