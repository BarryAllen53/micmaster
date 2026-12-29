# Contributing to MicMaster

Thank you for helping make MicMaster better. This guide explains how to report problems, suggest ideas and send changes.

## Ways to help

- **Report a bug** with the [bug report form](https://github.com/BarryAllen53/micmaster/issues/new?template=bug_report.yml).
- **Suggest an effect or feature** with the [feature request form](https://github.com/BarryAllen53/micmaster/issues/new?template=feature_request.yml).
- **Report an accessibility problem**, such as a control that NVDA or JAWS reads wrongly, with the [accessibility form](https://github.com/BarryAllen53/micmaster/issues/new?template=accessibility.yml).
- **Ask a question** in [Discussions](https://github.com/BarryAllen53/micmaster/discussions).
- **Send a pull request** with a fix or improvement.

Before opening an issue, search the [existing issues](https://github.com/BarryAllen53/micmaster/issues) to see if it is already known.

## Setting up

1. Install Rust from [rustup.rs](https://rustup.rs). The stable toolchain is used.
2. Fork the repository and clone your fork.
3. Build and run:

```powershell
cargo build --release
.\target\release\micmaster.exe
```

## Code style

- Format with `cargo fmt`. The settings are in `rustfmt.toml`.
- Keep `cargo clippy --release --all-targets -- -D warnings` clean.
- Run `cargo test --release`.
- Write code that explains itself through clear names. The project does not use code comments.
- Remove code, imports and dependencies that a change makes unused.
- Do not leave placeholders, stubs or unfinished code paths.
- The audio thread must never block, allocate on every sample or take a lock it cannot get immediately.

## Fuzz tests

Code that reads files or typed text has fuzz tests in `fuzz/fuzz_targets`: `settings`, `typed_values` and `update`. CI runs them on every pull request. To run one yourself, open a *Developer PowerShell for Visual Studio* with the C++ AddressSanitizer component installed:

```powershell
cargo install cargo-fuzz
rustup toolchain install nightly
cargo +nightly fuzz run settings fuzz/corpus/settings fuzz/seeds/settings -- -max_total_time=60
```

## Accessibility rules

MicMaster is used by blind and low vision people. Every change to the interface must keep these true:

- Every control is a standard Windows control that screen readers can read.
- Every control can be reached with Tab and has an Alt shortcut shown in its label.
- Status and errors are readable as text, never only as color or sound.
- New settings have clear names that say what they do and include their unit.

Please test interface changes with NVDA before sending them.

## Pull requests

1. Create a branch from `main` with a short descriptive name.
2. Keep each pull request focused on one change.
3. Update `CHANGELOG.md` under **Unreleased**.
4. Make sure the CI checks pass.
5. Describe what you changed, why, and how you tested it, including how it sounds.

## Releases

Maintainers release by updating the version in `Cargo.toml` and `CHANGELOG.md`, then pushing a tag such as `v1.3.0`. The release workflow builds the Windows program and publishes it.

## Code of Conduct

By taking part you agree to follow the [Code of Conduct](CODE_OF_CONDUCT.md).
