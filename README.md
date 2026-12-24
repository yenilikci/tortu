# tortu

[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)

Shows what is filling your disk as a terminal aquarium and helps you clean it up safely

tortu never deletes a file. The clean-up only moves what you picked to the Trash, and only after you say yes.

> **Early development.** Everything described here works, but there is no release yet.

## Install

Works on macOS. The code supports Linux too, but nobody has tried it there yet.

There is no release yet, so build it from source with [rustup](https://rustup.rs):

```sh
git clone https://github.com/yenilikci/tortu
cargo install --locked --path tortu
```

## Usage

```sh
tortu ~/Downloads
```

![Fish, turtles and a whale in an aquarium, with the names and sizes of the largest files and of what grew](docs/aquarium.png)

All files in the pictures and examples are made up.

The aquarium is a chart of the folder:

- **Depth is age.** What changed today swims at the surface, and what nobody changed for a year is at the bottom. An age with more in it gets more room.
- **Length is size.** The largest entries are animals, up to 40 in a large window, and up to 150 more are plankton. An entry that you select in the list becomes an animal too, however small it is.
- **The animal is the kind.** Turtles are folders. Pictures are angelfish, films and music are tangs, archives are pufferfish, code is a tetra, documents are clownfish, and other files are goldfish. From 1 GB, a file is a shark, and from 10 GB a whale. After a year without a change, only bones are left.
- **Fat is growth.** What grew by 10 MB or more since the newest record from an earlier day is fatter and has the change next to its name, for example `+700.0 MB`. This works in your home folder and below it, once [`tortu record`](#what-made-it-grow) has saved a record.
- **Murky water is a full disk.** From 75% on, the water gets murkier and the animals get slower. The line under the picture says how full the disk is. The water gets clear again as soon as there is more room, for example when you empty the Trash.

![The same aquarium in murky green water. The line under it says that the disk is 97% full](docs/murky.png)

| Key | What it does |
| --- | --- |
| `Tab`, `Shift+Tab` or the up and down arrows | Select the next or the previous entry and show its details |
| `Enter` | Open the selected folder |
| `Backspace` | Go to the folder above |
| `Space` | Put the selected entry into the basket, or take it out |
| `T` | Look at the basket, and move it to the Trash |
| `/` | [Find](#find-things) entries by name, size and age |
| `N` | Put everything that the search found in this folder into the basket |
| Left and right arrows, or `[` and `]` | Go to an [earlier day](#earlier-days) and back |
| `Esc` | Select nothing, then end the search, and then go back to today |
| `L` | Switch between the aquarium and a list without motion |
| `Q` | Quit |

The aquarium looks best in a terminal with 24-bit colors. It also works with 256 colors, and without colors if `NO_COLOR` is set. In a window smaller than 50 by 17 characters, you see the list.

### Find things

![The same aquarium in dark water, with a green ring of sound. A shark and a blue fish are bright, and three turtles have something inside that fits](docs/sonar.png)

Press `/` and write what you look for. The sonar shows it while you write: what fits is bright, and the rest is dark. An entry has to fit every word:

| Word | What it finds |
| --- | --- |
| `.mp4` or `wedding` | A part of the name. Capitals and marks on letters do not matter, so `ozet` finds `Özet.pdf` |
| `>500mb` or `<1.5gb` | A size, in `b`, `kb`, `mb`, `gb` or `tb` |
| `>1y` or `<7d` | The time since the last change, in `d`, `w`, `mo` or `y` |
| `/` | Folders, because their names end with it |
| `=` | Files of 10 MB or more that have a copy somewhere in this folder |

The sonar also hears what is inside folders, if it takes 10 MB or more. Such a folder is half as bright and says how much is in it. Open it, and the search goes with you.

`Enter` ends the writing. After that, `Tab` selects only what was found, `L` lists only that, and `N` puts it into the basket, up to 200 entries at once. What is inside folders stays out of the basket until you open them. Nothing moves before you say yes.

For `=`, tortu reads the files that have the same length and compares every byte, on another thread. The first line shows how much is done. Select a file to see where its copy is. `N` always leaves one copy of each file, and takes the ones with the longest names first, such as `film (1).mp4`. Files that are only in the cloud are left out, so nothing is downloaded. Only the files of today can be compared.

On APFS, a copy that was made in the Finder can share its space with the first file. Then you get less space back than its size.

### Clean up

![The question before the clean-up: 11 files and folders with their sizes, ages and paths. A note says that one of them can be installed again](docs/clean-up.png)

1. Select an entry and press `Space`, or [find](#find-things) several and press `N`. They are in the basket now and hang on fishing lines. The basket stays with you when you go to other folders.
2. Press `T`. You see everything in the basket with its path, size and age. `Space` takes something out again.
3. Press `Y` to move all of it to the Trash. No other key does that, and `Esc` goes back.

The disk has the space again when you empty the Trash. Until then, you can take everything back out of it.

Some things stay where they are, and tortu tells you why:

- What changed after the scan. tortu looks at every file and folder again right before it moves it.
- Your home folder, the Trash, and every folder that has one of them in it.
- What is directly in `/`, such as `/usr`, because the system may need it.
- Folders that tortu cannot read completely.
- The data of Docker and the simulators of Xcode. They break without it, so tortu shows the command that cleans them up, and does not run it.

If a `target` folder is next to a `Cargo.toml`, or a `node_modules` folder next to a `package.json`, tortu says that it can be made again.

On macOS, the clean-up needs version 15 or newer. On Linux, it is made for files on the same disk as the Trash of your home folder. Nobody has tried that yet, so test it with a file that you do not need.

### Earlier days

![The same aquarium nine days earlier, in the brown colors of an old photograph. The date is at the top, and some animals are smaller](docs/past.png)

With a few [records](#what-made-it-grow), the left arrow takes your home folder back to the day of the record before, and the right arrow forward again. What is there on both days stays in its place and changes its size, so you see what grew. You can also open folders that no longer exist.

A record has only what took 10 MB or more, so smaller things are missing. The basket is only for today.

Today, the right arrow looks into the future: it tells when the disk is full at the pace of the last 30 days. `tortu record` and `tortu summary` tell it too. This needs at least four records from a week or more, and a home folder that grows steadily. Otherwise tortu does not guess.

### List

![The entries of the aquarium as a list with sizes, bars, ages and names. What grew has the change next to its name](docs/list.png)

`L` shows the aquarium as a list. To get one without the aquarium, for example for a script:

```sh
tortu scan ~/Downloads
```

```text
420.0 MB  3 years    eggs-in-one-basket.zip
180.0 MB  today      long-story-short.mov
 41.0 MB  4 months   holiday-snaps/
641.0 MB             total
```

The list shows the space each entry takes on disk, largest first, and the time since the newest change inside it. Files with several hard links count once. Symbolic links and other disks are not followed. Anything that could not be read is listed at the end.

### What made it grow

```sh
tortu record
```

```text
Your home folder takes 18.8 GB.
Since 2026-12-23: +458.8 MB
+364.0 MB  ~/great-white-wedding.mp4
 +29.4 MB  ~/just-keep-swimming.mp4
 +18.0 MB  ~/side-projects
 +15.0 MB  ~/memory-leak.sqlite
 +11.8 MB  ~/node_modules
At the pace of the last 30 days, the disk is full in about 7 weeks.
```

This saves the size and the age of every file and folder of 10 MB or more in your home folder, one record a day, and compares it with the record before. The report names what explains the change: it goes down into a folder as long as a few things inside make up at least 80% of its growth. What only one of the two scans could read does not count as a change.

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
- Nothing in tortu deletes your files. Only the clean-up in the aquarium moves them, to the Trash, after you press `Y`. Everything else only reads them.
- `tortu record` and `tortu summary` write only the records of tortu. They hold names, sizes and dates of your files, stay on your computer, and only your user account can read them.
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
