# Changelog

All notable changes to this project are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.1] - 2027-01-02

### Fixed

- A file that `N` put into the basket as a copy stays where it is if its last copy changed or is gone since they were compared. Before, the only file with that content could move to the Trash.
- A file in the Trash, or the same file at a second place, no longer counts as a copy. Before, looking for copies a second time could move the last one to the Trash too.

## [0.1.0] - 2026-12-26

### Added

- `tortu [folder]` shows a folder as an aquarium. Depth is age, length is size, and each kind of file is another animal. The keys select an entry, open folders and switch to a list. What grew since the last record is fatter and shows by how much.
- A clean-up in the aquarium: `Space` puts an entry into the basket, and `T` shows the basket and moves it to the Trash after a yes. What changed after the scan, what tortu cannot read and what another program needs stays where it is.
- A search in the aquarium: `/` finds entries by name, size and age, for example `>500mb >1y .mp4`, also inside folders. `N` puts what it found into the basket.
- `=` in the search finds files of 10 MB or more with the same content. `N` leaves one copy of each.
- Water that gets murky, and animals that get slower, when the disk is more than 75% full.
- Earlier days in the aquarium: the left and right arrows, or `[` and `]`, show the home folder as the records tell it. What is there on both days stays in its place and changes its size.
- A forecast of when the disk is full, from the growth of the last 30 days. `tortu record` and `tortu summary` show it, and the right arrow does in the aquarium of today.
- `tortu scan` lists the entries of a folder by the space they take on disk.
- `tortu record` saves one record a day of what is large in the home folder, and shows how the total changed and which files and folders explain it.
- `tortu summary` shows the last change at once, for the start of a terminal, and makes the record of today in the background.
