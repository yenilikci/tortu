#!/usr/bin/env bash
# Every check a change must pass. GitHub only runs the linter and the tests, so
# run this before each commit. Run `cargo fmt --all` first to fix formatting.
set -euo pipefail
cd "$(dirname "$0")/.."

install="cargo install --locked cargo-deny@0.22.2 typos-cli@1.53.0 cargo-llvm-cov@0.9.4"
# Cargo finds its own tools even when ~/.cargo/bin is not on the PATH.
for tool in "cargo deny" "cargo llvm-cov" typos; do
  $tool --version > /dev/null 2>&1 || { echo "Missing $tool. Install the tools with: $install"; exit 1; }
done
command -v npx > /dev/null || { echo "Missing npx, which runs jscpd. Install Node.js."; exit 1; }
msrv=$(sed -n 's/^rust-version = "\(.*\)"/\1/p' Cargo.toml)
if ! rustup toolchain list | grep -q "^$msrv"; then
  echo "Missing Rust $msrv. Install it with: rustup toolchain install $msrv --profile minimal"
  exit 1
fi

# Fail on warnings in this crate, not in dependencies.
export CARGO_BUILD_WARNINGS=deny

cargo fmt --all --check
cargo clippy --all-targets --all-features --locked
# Runs the tests, and lists the lines no test reaches.
cargo llvm-cov --all-features --locked --show-missing-lines --fail-under-lines 100
cargo doc --no-deps --all-features --locked
# In its own folder: in target/, this build makes the next `cargo build` follow
# the packaged copy of the sources and miss later changes.
cargo package --locked --allow-dirty --quiet --target-dir target/package-check
npx --yes jscpd@5.4.4 --min-lines 5 --min-tokens 50 --threshold 0 src tests
cargo deny check
typos

# Keys, and the home folder of whoever runs this, in any file that is not ignored.
# It prints only the file names, so that a key does not end up in a log.
name=$(basename "$HOME" | sed 's/[^A-Za-z0-9]/./g')
found=$(git grep --untracked -IlE \
  -e '-----BEGIN [A-Z ]*PRIVATE KEY' \
  -e '(^|[^A-Za-z0-9])(gh[opsur]_|github_pat_|cio)[A-Za-z0-9_]{32}' \
  -e '(^|[^A-Za-z0-9])AKIA[0-9A-Z]{16}' \
  -e '(Users|home)[\/]+'"$name"'([^A-Za-z0-9]|$)' || [ $? = 1 ])
[ -z "$found" ] || { echo "A key or a path with your user name is in:"; echo "$found"; exit 1; }

cargo "+$msrv" check --locked --all-targets --all-features
echo "All checks passed."
