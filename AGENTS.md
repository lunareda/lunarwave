# FerroWave — instructions for agents

FerroWave is FerroEDA's pure-Rust waveform library and viewer (see `README.md`). FerroSchem
(`ferro-eda/ferroschem`) depends on it by a git dependency pinned to a tag.

License: **GPL-3.0-or-later**. Every source file starts with `SPDX-License-Identifier: GPL-3.0-or-later`.

## Rules for every change
- **No minor commits:** group related changes into one meaningful commit. Never force-push, and
  never rewrite history that is already pushed.
- **No commercial tool names** anywhere in the repository: files, code, comments or commit
  messages. Describe the feature instead. `cargo xtask brand-check` checks files, and
  `cargo xtask brand-check --message <file>` or `--commits <range>` checks commit messages. Run it
  before every commit and push.
- **Never crash on a file:** every reader checks sizes before it sets memory aside and returns an
  error for damaged or hostile input. No `unwrap`, `expect` or `panic` outside tests, and
  `unsafe_code` is forbidden.
- **Layers:** `cargo xtask layers` keeps the crates in order (`ferrowave`, then `ferrowave-raw`,
  then `ferrowave-egui`); a crate depends only on crates before it, never on a FerroSchem crate, and
  only `ferrowave-egui` may use egui. A new crate goes into the list in `xtask/src/main.rs`.
- **egui version:** keep it the same as FerroSchem's, and bump both together.
- **Saved data:** keep the JSON field names of saved views, notes and measurements, so views that
  users saved keep loading. A test loads one saved before the split.
- **Right-sized files:** one cohesive job per file, roughly 150 to 650 lines with tests.
- **Versions:** `0.x` tags. A change FerroSchem needs gets a new tag; FerroSchem then bumps its
  pinned tag in one commit.

## Reference material
`reference/` and `memory_bank/` are gitignored and never committed. Anything ported from another
project is recorded in `ATTRIBUTION.md`.

## Checks before every commit
The list in `README.md` under "Checks". All must pass.
