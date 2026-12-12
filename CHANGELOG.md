# Changelog

User-facing changes are maintained here. Add changes to **Unreleased** as
part of the pull request; stable release tags require a matching version
section.

## Unreleased

- Add pull-request quality checks and multi-platform rolling release builds.
- Print release channel, commit, build date, and target with `sportui --version`.
- Add per-user installers, verified update downloads, and a searchable Settings
  hub with persisted matchday defaults.
- Add official provider-page links and an explicit viewing-region preference;
  show match availability only when an event listing is verified, current,
  and region-matched.

## [0.1.0]

- Initial release of the football matchday TUI with fixture discovery,
  provider status, match details, and authorized browser handoff.
- Include per-user installers and verified stable/rolling update discovery,
  explicit update confirmation, rollback on failed restart, and retained
  “What's New” notes.
- Add searchable matchday Settings, persisted competition/date/status choices,
  filter reset, provider setup guidance, and first-run checklist.
