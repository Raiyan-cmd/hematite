# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html). Entries
below `Unreleased` are generated from Conventional Commits at release time.

## [Unreleased]

### Added

- Workspace with `hematite-core` (domain and diagnostics), `hematite-android`
  (device bridge client) and `hematite-cli`.
- `hematite doctor` with human and `--json` output.
- `hematite devices` listing phones and their connection state, including the
  unauthorized prompt and offline cables.
- Device bridge client: host-protocol queries, transport switching, and framed
  shell execution with exit status.
- `hematite photos` streaming copies over the device's file protocol, with\n  skip-if-present resume and per-file failure reporting.\n- CI on Windows and Linux: formatting, clippy, tests, dependency policy.

[Unreleased]: https://github.com/Raiyan-cmd/hematite/commits/main
