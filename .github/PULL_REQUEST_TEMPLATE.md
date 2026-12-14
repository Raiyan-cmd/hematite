## What changed

<!-- One paragraph. What was wrong or missing, and what this does about it. -->

## How it was checked

<!-- Commands you ran, and what they printed. "cargo test" alone is not enough
     if the change touches a parser or a device path: say what you fed it. -->

## Checklist

- [ ] `cargo fmt --all` and `cargo clippy --all-targets --all-features -- -D warnings` pass
- [ ] `cargo test --all-features` passes
- [ ] New behaviour has a test, or the PR explains why one is not possible
- [ ] Public items have doc comments
- [ ] Commit messages follow Conventional Commits
- [ ] No personal data, device serial numbers or message contents in fixtures
