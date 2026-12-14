# Security policy

## Supported versions

Hematite is pre-alpha. Only the latest commit on `main` receives fixes. Once
releases begin, the latest minor version is supported.

## Reporting a vulnerability

Please do **not** open a public issue for a security problem.

Use GitHub's private reporting: **Security → Report a vulnerability** on this
repository. If that is unavailable, contact a maintainer directly and say you
have a security report.

Include:

- what the problem allows an attacker to do;
- the version and platform;
- the smallest reproduction you can manage;
- whether you plan to publish, and your preferred credit.

You can expect an acknowledgement within three working days and a decision on
severity and timing within ten. Please give us a reasonable window to ship a fix
before publishing; we will credit you in the advisory unless you ask otherwise.

## What is in scope

- The `hematite` binary, its libraries, and the desktop app.
- Handling of untrusted input: phone filesystems, backup archives, and device
  metadata are all treated as hostile.
- The build and release pipeline.

## What is out of scope

- Vulnerabilities in Android or its debugging bridge itself.
- Physical access to an unlocked, already-authorized device.
- Denial of service that requires the user to point the app at their own
  enormous file.

## How the project protects you

- No telemetry, no account, no network call during a transfer.
- Releases are built by CI with build attestations; verify the checksum before
  installing.
- Dependencies are checked for advisories and licence compatibility on every
  pull request.
