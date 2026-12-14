# Contributing to Hematite

Thanks for helping. This project favours small, reviewable changes and honest
tests over broad rewrites.

## Set up

1. Install the [Rust toolchain](https://rustup.rs) (stable, MSVC on Windows).
2. On Windows, install the **Desktop development with C++** workload if you do not
   already have a linker; Rust needs it.
3. Clone, then:

   ```console
   cargo build
   cargo test
   cargo run -- doctor
   ```

## Before you open a pull request

```console
cargo fmt --all
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
```

CI runs the same commands on Windows and Linux. A pull request that adds
behaviour without a test, or leaves a warning, will be asked to fix that first.

## What makes a good change

- **One purpose per pull request.** A bug fix and a refactor in the same branch is
  two reviews.
- **Explain the why.** The commit body should say what was wrong or missing, not
  restate the diff.
- **Test the claim.** If you fix a parser, include the input that used to fail.
  Prefer a real captured fixture over a hand-written one.
- **Keep platform code isolated.** Anything OS-specific belongs behind a trait in
  its own crate, so the Linux port stays a port and not a rewrite.
- **No new dependency without a reason.** Say what it buys in the pull request.
  Licences must be compatible (MIT, Apache-2.0, BSD, ISC, MPL-2.0).

## Commits and releases

We use [Conventional Commits](https://www.conventionalcommits.org):

```
feat(android): detect devices without a running adb server
fix(engine): resume a chunked copy at the last verified offset
docs: explain the backup container layout
```

Types: `feat`, `fix`, `perf`, `refactor`, `docs`, `test`, `build`, `ci`, `chore`.
Breaking changes get `!` and a `BREAKING CHANGE:` footer. Version numbers and the
changelog are generated from these messages, so the prefix matters.

## Reporting bugs

Include the app version (`hematite version`), the output of
`hematite doctor --json`, your Windows version, and the phone model with its
Android version. Redact serial numbers and anything personal before pasting.

## Code of conduct

By taking part you agree to the [Code of Conduct](CODE_OF_CONDUCT.md). Report
unacceptable behaviour to the maintainers privately.
