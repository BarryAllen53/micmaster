# Security Policy

## Supported versions

Only the latest release receives security fixes.

| Version | Supported |
| --- | --- |
| 1.7.x | Yes |
| Older | No |

## Reporting a vulnerability

Please do not report security problems in public issues.

Use [GitHub private vulnerability reporting](https://github.com/BarryAllen53/micmaster/security/advisories/new) instead. Include what you found, how to reproduce it and which version you used.

You can expect a first answer within 7 days. If the report is confirmed, a fix is released as soon as possible and you are credited in the release notes unless you prefer otherwise.

## Scope

MicMaster processes sound on your computer and never sends it anywhere. Its only network access is to GitHub, to look for a new release, download it and check its SHA-256 checksum. It reads and writes its settings, its presets, the recordings you make and its own update files.

Reports about crafted settings, preset or update files, crashes caused by audio devices, the updater or the release build process are welcome.

## How the code is checked

- CodeQL, Clippy and the tests run on every change to `main`.
- Fuzz tests in `fuzz` feed random settings, typed values and update files to the program on every pull request and every week.
- Dependabot watches the dependencies, and every GitHub Action is pinned to an exact commit.
