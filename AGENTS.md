# AGENTS.md

Rust bin crate. This file is the only process document: keep changes small and do not add plan, handover or design-note files. Put decisions in the pull request description.

## Commands

```sh
cargo fmt --all
scripts/check.sh   # every check; it says what to install if a tool is missing
```

Run both in one shell command (`cargo fmt --all && scripts/check.sh`) before you say a change is done. GitHub only lints and tests, on macOS and Linux (`.github/workflows/tests.yml`); nothing else runs the other checks. Keep to the `rust-version` in `Cargo.toml`: the script needs that toolchain.

## Rules

- The quality bar is 100% line coverage, no duplicated code and no open findings from the linters. The script enforces it. Reach it with tests that check behaviour, never by excluding code or lowering a limit.
- The lints in `Cargo.toml` enforce the code rules: no `unsafe`, no `unwrap`/`expect`/`panic!` outside tests, docs with `# Errors` and `# Panics` sections on public items. Fix the code. An `#[allow]` needs `reason = "..."`; a lint enforces that.
- Doc examples use `?`, not `unwrap`.
- A new dependency: add it with `cargo add`, which picks a version that fits `rust-version`. Check its licence against `deny.toml` and prefer `default-features = false`.
- Commit `Cargo.lock`; the checks run with `--locked`.
- Every tracked file must be fit to publish. Never commit secrets, `.env` files, tokens, personal paths, personal email addresses, or real file names from someone's disk. Private notes and real scan output go in `local/`, which git ignores.
- Commit messages are in English and follow Conventional Commits (`feat:`, `fix:`, `docs:`, `chore:`). Add a line under `Unreleased` in `CHANGELOG.md` for a change users notice.
