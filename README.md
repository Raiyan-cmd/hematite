# Hematite

**Move your data between Android phones and your PC — fast, verifiable, and open.**

Hematite copies contacts, messages, call logs, calendars, photos, videos and
music from an Android phone to your computer, and from one phone to another
through the computer. Every file is checksummed as it moves, and an interrupted
transfer resumes where it stopped instead of starting over.

> **Status: pre-alpha.** The foundation is being built in the open. Nothing here
> touches a phone yet; see the roadmap for what lands next.

## Why another transfer tool

- **Fast.** A Rust engine streams files with bounded memory, hashes with BLAKE3
  and keeps the USB link saturated instead of copying file by file in a shell.
- **Honest.** `hematite doctor` tells you exactly what is missing on your machine
  rather than failing silently behind a spinner.
- **Resumable.** Kill the app, unplug the cable, come back later: verified
  transfers resume from the last completed chunk.
- **Agent-ready.** Every command has a `--json` form and the engine is exposed
  over MCP, so scripts and AI agents can drive the same code a person does.
- **No account, no cloud.** Your data goes phone ⇄ computer. Nowhere else.

## Install

Not released yet. The first public build will ship a signed Windows installer
from GitHub Releases.

## Quick start

```console
$ hematite doctor
Hematite 0.1.0 readiness check

  platform   ok    Windows on x86_64
  adb        warn  Android's device bridge (adb) was not found...
  webview2   ok    WebView2 runtime present
  data-dir   ok    C:\Users\you\AppData\Local\Hematite

Not ready yet. Fix the lines marked `fail` above.
```

Machine-readable form, for scripts:

```console
$ hematite doctor --json
```

See which phones the computer can see:

```console
$ hematite devices
1 phone connected

  R58M1234                 ready
```

Read contacts and messages:

```console
$ hematite contacts --out contacts.json
134 contacts on R58M1234

$ hematite messages --out messages.json
388 messages on R58M1234 (264 received, 124 sent)
```

Copy photos, and optionally videos:

```console
$ hematite photos --out D:\phone-backup --videos
  [1/1650] 20260415_010608.jpg (3.1 MB)
  [2/1650] 20260415_010612.jpg (2.8 MB)
  ...
Copied 1650, skipped 0, failed 0 (4.2 GB total) into D:\phone-backup
```

Running the same command again skips files that are already there, so an
interrupted copy is resumed by simply repeating it.

## How it works

```
hematite-core      domain types and diagnostics, no platform code
hematite-cli       the `hematite` command
hematite-android   ADB transport and per-datatype extractors   (next)
hematite-engine    transfer planning, verification, resume     (next)
hematite-ui        Tauri desktop app                           (later)
```

The Android transport talks to the standard Android device bridge, which is what
makes the app work across manufacturers instead of only the phones we happen to
own.

## Roadmap

| Milestone | Goal |
| --- | --- |
| 0 | Foundation: workspace, CI, `doctor` — **done** |
| 1 | Detect phones, authorize, hotplug — **discovery done** |
| 2 | Extract contacts, messages, call logs, calendars, media — **contacts, messages and photos done** |
| 3 | Transfer engine with resume and verification |
| 4 | Backup and restore |
| 5 | Windows desktop app |
| 6 | Agent interface (MCP + JSON) |
| 7 | WhatsApp migration |
| 8 | v0.1.0 release |
| 9 | Linux |

## Contributing

Bug reports and pull requests are welcome. Start with
[CONTRIBUTING.md](CONTRIBUTING.md). By participating you agree to the
[Code of Conduct](CODE_OF_CONDUCT.md).

Security issues: please follow [SECURITY.md](SECURITY.md) instead of opening a
public issue.

## Licence

Dual-licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT licence ([LICENSE-MIT](LICENSE-MIT))

at your option. Unless you state otherwise, any contribution you intentionally
submit for inclusion in the work shall be dual-licensed as above, without any
additional terms or conditions.

## Not affiliated with Wondershare

Hematite is an independent project. It is not affiliated with, endorsed by, or
derived from MobileTrans or any other commercial transfer product.
