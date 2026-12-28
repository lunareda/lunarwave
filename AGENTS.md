# LunarWave — instructions for agents

LunarWave is LunarEDA's pure-Rust waveform library and viewer (see `README.md`). LunarSchem
(`lunareda/lunarschem`) depends on it by a git dependency pinned to a tag. LunarWave keeps
LunarSchem's rules wherever they apply to a library and a standalone app.

License: **GPL-3.0-or-later**. Every Rust file starts with `// SPDX-License-Identifier: GPL-3.0-or-later`
(`cargo xtask headers` checks it).

## Start and end of every session
- `plan/STATUS.md` holds where the work stands and the next step. Read it first; update it at the
  end of every task so a new session can carry on. Decisions live in `plan/adr/`; the decisions
  that created LunarWave are LunarSchem's ADR 0009 and ADR 0023 and `plan/lunarwave-split.md` in
  LunarSchem.

## Git
- Commit, push or tag only when the user asks. Never force-push, and never rewrite history that
  is already pushed.
- **No minor commits:** group related changes into one meaningful commit per finished item.
- Commits made by an agent carry the user's co-author line:
  `Co-authored-by: lokesh31415 <47353267+lokesh31415@users.noreply.github.com>`.

## No commercial names
Never mention commercial or closed-source product names or trademarks anywhere in the repository:
code, comments, test names, docs, Markdown files and commit messages. Describe the feature
instead. Nominative references to open-source tools and file formats that LunarWave reads (SPICE
`.raw`, VCD, FST, ngspice) are fine. `cargo xtask brand-check` knows a list of names, not every
one, so read what you write too. Run it before every commit, check the message with
`cargo xtask brand-check --message <file>`, and check commits before a push with
`cargo xtask brand-check --commits <range>`. Never commit anything that fails.

## Never crash
A crash loses a user's work. This outranks feature work.
- No `unwrap()`, `expect()`, `panic!`, `todo!`, `unimplemented!`, `unreachable!` in non-test code;
  no `unsafe` (`unsafe_code = "forbid"`). Every crate root carries the matching
  `#![deny(clippy::...)]` (`cargo xtask headers` checks it).
- Errors are `Result<T, E>` with `?`. Every reader has its own error type and size limits.
- Input-derived numbers and files are hostile: `get()` not `[i]`, finite checks, size and loop
  caps checked before memory is set aside.
- Every crash fix lands with a regression test.

## Layers
`cargo xtask layers` enforces the order `lunarwave` → `lunarwave-raw` (and later
`lunarwave-vcd`, `lunarwave-fst`) → `lunarwave-egui` → `apps/`. A crate depends only on crates
before it, never on a LunarSchem crate. Only `lunarwave-egui` may use egui, and no library crate
uses eframe, winit, wgpu or rfd; only the app does. A new crate goes into the list in
`xtask/src/main.rs`.
- **Web is first-class:** the library crates compile to `wasm32-unknown-unknown` (CI checks it):
  no threads, filesystem or process spawning outside `cfg(not(target_arch = "wasm32"))`.
- **egui version:** keep it the same as LunarSchem's, and bump both together.

## The widget
- It draws with the host's colours (`WaveChrome`, the plot theme) and its own small controls in
  `menus/controls.rs`. No raw `egui::Window`, `egui::Area` or hard-coded colours outside
  `menus/chrome.rs`, `menus/controls.rs` and the plot painter `paint/mod.rs`;
  `cargo xtask ui-components` fails on them. Any
  other exception carries `// ui-components: allow: <reason>`.
- Control ids stay stable: LunarSchem's web bridge, agent tests and layout snapshots use them.
- Every action a person can take in the viewer must be reachable without the mouse by the host
  (the app or LunarSchem), so scripts and agents can drive it.

## Saved data and compatibility
- Keep the JSON field names of saved views, notes and measurements, so views that users saved keep
  loading. A test loads one saved before the split.
- `.raw` files that LunarSchem reads today keep reading the same way.

## Dependencies
GPL-3.0-or-later compatible only (MIT, Apache-2.0, BSD, MPL). Never add GPL-2.0-only,
proprietary or non-commercial code. Anything ported from another project is recorded in
`ATTRIBUTION.md`.

## Tests: few and meaningful
- Add a test only if it protects user data, prevents a crash, guards a bug that really happened,
  or checks the main behaviour of a feature or a file format.
- Never test exact colours, fonts, pixel positions, spacing, icons or wording. No sweeps over
  sizes or themes. One behaviour, one test; extend an existing test where possible.
- Real simulator output for tests lives in `fixtures/raw`, with the netlists and `make.sh` that
  regenerate it; prefer it to hand-written `.raw` text when a test needs a whole file.
- Normally 3 to 6 new tests per piece of work and 1 per bug fix. Never delete, ignore or weaken a
  test because it fails.

## Files
One cohesive job per file, roughly 150 to 650 lines with tests; over 700 is a sign to split.

Each crate's `src/` groups files into folders by area, with `lib.rs` declaring only the folders:
- `lunarwave`: `model/`, `expr/`, `analysis/`, `layout/`, `render/` and `spec.rs`.
- `lunarwave-egui`: `state/`, `paint/`, `interact/`, `menus/`, `analysis/` and `spec/`.

No file is named `extras` or `misc`; name a file for what it holds. Tests that use the public API
go in the crate's `tests/` folder. A test that needs private items goes in a sibling `tests.rs`
next to the code (`#[cfg(test)] mod tests;`), never inline in the source file.

## Reference material
`reference/` and `memory_bank/` are gitignored and never committed.

## Checks before every commit
`cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && cargo xtask layers && cargo xtask ui-components && cargo xtask headers && cargo xtask brand-check`, and the browser build in `README.md`. GitHub runs all of them on every pull request into `main`, and on `main` after each merge.
