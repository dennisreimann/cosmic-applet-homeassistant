# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

The **Unreleased** section accumulates changes as they land; its entries are
used verbatim as release notes when cutting a new release (the section is
then renamed to the new version and emptied).

## [Unreleased]

## [1.3.0] - 2026-12-29

### Fixed

- Connection problems (unreachable instance, invalid URL, auth or server
  errors) now show a single error message in the popup instead of one
  per entity; the message is displayed in the theme's destructive
  (red) color. Entity-specific errors (e.g. 404) remain per entity.

### Dependencies

- `cargo update` works fully again: upstream renamed
  `cosmic-settings-daemon` and `switcheroo-control` in
  dbus-settings-bindings `main` (to `-zbus`, zbus 6), while the pinned
  libcosmic rev still requires the old names. Both crates are now
  vendored under `vendor/` (MPL-2.0 snapshots at the revision the build
  already used) and attached via `[patch]`; all other dependencies of
  that repo (and the rest of the tree) update normally.
- Dependency refresh via full `cargo update` (git dependencies of the
  pinned libcosmic tree: cosmic-panel, cosmic-protocols,
  freedesktop-icons, …).
- Direct dependency major bumps: reqwest 0.12 → 0.13 (TLS feature now
  `rustls`), httpmock 0.7 → 0.9.

## [1.2.2] - 2026-11-14

### Fixed

- Numeric entity values are rounded to at most three decimal places in
  the panel line and the popup (e.g. `23.456789` → `23.457`); trailing
  zeros are trimmed (`23.500` → `23.5`) and non-numeric states (e.g.
  `on`) are displayed unchanged.

## [1.2.1] - 2026-11-13

### Fixed

- Dependency refresh closes the Dependabot-class findings (rustls ≥
  0.23.46, quinn-proto ≥ 0.11.15) via `cargo update` + targeted bumps;
  direct dependencies updated to dirs 7 and toml 1.
- libcosmic is now pinned to the verified revision so `cargo update`
  cannot silently move the applet's UI base (see AGENTS.md).

## [1.2.0] - 2026-11-13

### Fixed

- A settings save mid-refresh no longer spawns parallel refresh chains
  (generation-based sequencing; stale results and timers are discarded).
- Failed entity fetches keep the last known values and are listed in the
  popup (`fetch-error`); entity URLs are built via the URL builder, so
  entity IDs are no longer percent-encoded twice.
- Config writes are atomic (tempfile, 0600 before persist); TOML parse
  errors are logged instead of silently defaulting.
- Settings: invalid intervals and save failures are shown and the window
  stays open instead of closing as if saved; a broken config file is
  flagged at startup.
- Release archives now ship the settings binary and icon; `install.sh`
  works from a source checkout and an extracted archive, from any cwd.

## [1.1.0] - 2026-10-30

### Fixed

- Failed fetches (network errors, HTTP errors, invalid responses) now keep
  the last known values and clock instead of wiping them.

## [1.0.0] - 2026-10-29

### Added

- Initial release: native COSMIC panel applet displaying a configurable
  list of [Home Assistant](https://www.home-assistant.io/) entities
  directly in the panel.

[Unreleased]: https://github.com/dennisreimann/cosmic-applet-homeassistant/compare/v1.3.0...HEAD
[1.3.0]: https://github.com/dennisreimann/cosmic-applet-homeassistant/compare/v1.2.2...v1.3.0
[1.2.2]: https://github.com/dennisreimann/cosmic-applet-homeassistant/compare/v1.2.1...v1.2.2
[1.2.1]: https://github.com/dennisreimann/cosmic-applet-homeassistant/compare/v1.2.0...v1.2.1
[1.1.0]: https://github.com/dennisreimann/cosmic-applet-homeassistant/compare/v1.0.0...v1.1.0
[1.0.0]: https://github.com/dennisreimann/cosmic-applet-homeassistant/releases/tag/v1.0.0
