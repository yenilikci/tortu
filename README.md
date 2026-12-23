# tortu

[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)

Shows what is filling your disk as a terminal aquarium and helps you clean it up safely

> **Early development.** Only `tortu scan` and `tortu record` work so far. The aquarium, the growth report and the clean-up are not built yet.

## Install

Runs on macOS and Linux. There is no release yet, so build it from source with [rustup](https://rustup.rs):

```sh
git clone https://github.com/yenilikci/tortu
cargo install --locked --path tortu
```

## Usage

```sh
tortu scan ~/Downloads
```

```text
  6.2 GB  3 years    backup-2023.zip
  1.8 GB  today      meeting.mov
412.5 MB  4 months   photos/
  8.4 GB             total
```

The list shows the space each entry takes on disk, largest first, and the time since the newest change inside it. Files with several hard links count once. Symbolic links and other disks are not followed. Anything that could not be read is listed at the end.

```sh
tortu record
```

```text
Your home folder takes 48.2 GB.
Since 2026-12-18: +8.3 GB
```

This saves the size of every file and folder of 10 MB or more in your home folder, one record a day. Start early: a change can only be shown between two records. On macOS, your terminal may ask for access to some folders. tortu works without it and says how much it could not read.

## Privacy and safety

- tortu makes no network connections.
- `tortu scan` only reads. It does not change, move or delete anything.
- `tortu record` writes only its own records. They hold names and sizes of your files, stay on your computer, and only your user account can read them.
- The records are in `~/Library/Application Support/tortu/history` on macOS and `~/.local/share/tortu/history` on Linux (or below `$XDG_DATA_HOME`). Delete that folder to remove them.

## Development

Requires [rustup](https://rustup.rs). The toolchain version comes from `rust-toolchain.toml`.

```sh
cargo fmt --all
scripts/check.sh   # every check; it says what to install if a tool is missing
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for the workflow.

## Security

Please report vulnerabilities privately, as described in [SECURITY.md](SECURITY.md).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
