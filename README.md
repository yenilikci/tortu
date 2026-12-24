# tortu

[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)

Shows what is filling your disk as a terminal aquarium and helps you clean it up safely

> **Early development.** The aquarium, `tortu scan`, `tortu record` and `tortu summary` work. The clean-up is not built yet.

## Install

Runs on macOS and Linux. There is no release yet, so build it from source with [rustup](https://rustup.rs):

```sh
git clone https://github.com/yenilikci/tortu
cargo install --locked --path tortu
```

## Usage

```sh
tortu ~/Downloads
```

![Fish, turtles and a whale in an aquarium, with the names and sizes of the largest files and of what grew](docs/aquarium.png)

The aquarium is a chart of the folder:

- **Depth is age.** What changed today swims at the surface, and what nobody changed for a year is at the bottom. An age with more in it gets more room.
- **Length is size.** The 40 largest entries are animals, and up to 150 more are plankton. An entry that you select in the list becomes an animal too, however small it is.
- **The animal is the kind.** Turtles are folders. Pictures are angelfish, films and music are tangs, archives are pufferfish, code is a tetra, documents are clownfish, and other files are goldfish. From 1 GB, a file is a shark, and from 10 GB a whale. After a year without a change, only bones are left.
- **Fat is growth.** What grew by 10 MB or more since the newest record from an earlier day is fatter and has the change next to its name, for example `+700.0 MB`. This works in your home folder and below it, once [`tortu record`](#what-made-it-grow) has saved a record.

| Key | What it does |
| --- | --- |
| `Tab`, `Shift+Tab` or the up and down arrows | Select the next or the previous entry and show its details |
| `Enter` | Open the selected folder |
| `Backspace` | Go to the folder above |
| `Esc` | Select nothing |
| `L` | Switch between the aquarium and a list without motion |
| `Q` | Quit |

The aquarium looks best in a terminal with 24-bit colors. It also works with 256 colors, and without colors if `NO_COLOR` is set. In a window smaller than 50 by 17 characters, you see the list.

### List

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

### What made it grow

```sh
tortu record
```

```text
Your home folder takes 48.2 GB.
Since 2026-12-18: +8.3 GB
  +7.1 GB  ~/Downloads/backup.zip
  +1.4 GB  ~/Library/Caches
-200.0 MB  ~/old-project
```

This saves the size of every file and folder of 10 MB or more in your home folder, one record a day, and compares it with the record before. The report names what explains the change: it goes down into a folder as long as a few things inside make up at least 80% of its growth. What only one of the two scans could read does not count as a change.

Start early: a change can only be shown between two records.

```sh
tortu summary
```

This shows the newest record and what changed since the one before, without a scan, so it is instant. If there is no record of today yet, one is made in the background for the next time. To see it in every new terminal, add this line to `~/.zshrc` or `~/.bashrc` yourself; tortu never changes these files:

```sh
command -v tortu > /dev/null && tortu summary
```

On macOS, your terminal may ask for access to some folders. tortu works without it and says how much it could not read.

## Privacy and safety

- tortu makes no network connections.
- The aquarium and `tortu scan` only read. They do not change, move or delete anything.
- `tortu record` and `tortu summary` write only the records of tortu. They hold names and sizes of your files, stay on your computer, and only your user account can read them.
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
