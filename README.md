# FerroWave

FerroWave is a pure-Rust waveform library and viewer for circuit simulation results, from the
FerroEDA project. It reads SPICE `.raw` files (Binary and ASCII), VCD value change dumps
and FST files, plots them, measures them and exports SVG and PNG. FerroSchem uses it for its waveform viewer.

License: **GPL-3.0-or-later** (see `LICENSE` and `NOTICE`).

## Crates

| Crate | What it holds | Depends on |
|---|---|---|
| `ferrowave` | The dataset model, trace expressions, measurements, spectrum, plot layout and the SVG and PNG renderer | nothing else in FerroWave, no UI |
| `ferrowave-raw` | A bounded reader for SPICE `.raw` files, whole or streamed, with signal filtering and min-max downsampling that keeps narrow spikes | `ferrowave` |
| `ferrowave-vcd` | A bounded reader for VCD files: scopes, logic variables of any width with their aliases as digital traces, and real variables as analogue signals | `ferrowave` |
| `ferrowave-fst` | A bounded reader for FST files, the compressed binary form of the same data, giving the same traces as `ferrowave-vcd`; it holds a patched copy of the `fst-reader` crate (see `ATTRIBUTION.md`) | `ferrowave` |
| `ferrowave-egui` | The interactive viewer widget for egui: plot, cursors, notes, menus, toolbar, signal browser, side panel, overview strip, analysis tabs and saved views | `ferrowave`, egui |
| `ferrowave-app` (`apps/ferrowave`) | The standalone FerroWave app, program name `ferrowave` | all of the above, eframe, rfd |

## The FerroWave app

```sh
cargo run --release -p ferrowave-app -- out.raw other.raw   # open files, one tab each
ferrowave render out.raw -s 'v(out)' -s 'v(in)' --stack -o plot.png
ferrowave info out.raw                                     # list plots and signals
ferrowave render run.vcd -s tb.dut.count -o lanes.svg      # digital traces draw as lanes
```

- Open files from the File menu, by dropping them on the window, or on the command line.
  Recent files are on the start page and in File > Open recent.
- Overlay another file on the open one: its runs show beside the file's own, labelled with the
  file's name, and can be shown or hidden one by one.
- A file the simulator is still writing is followed: when it grows, the new samples are
  appended and the zoom, cursors and panes stay where they are. A half-written file keeps the
  last good data on screen. Reload by hand with Ctrl+R.
- The view of each file (shown signals, panes, cursors, notes, measurements) is saved beside it
  as `NAME.raw.ferrowave.json` and put back when the file opens again. Turn this off in the
  File menu.
- Export the view as SVG, PNG or CSV. Six themes, dark by default, and a text size setting.
- `cargo run -p ferrowave-app --example screenshots` draws the main views to
  `target/screenshots` without a screen.

## Depending on FerroWave from git

While the repository is private, cargo's own git client cannot sign in to fetch it. Have cargo
use the system's `git`, which uses your saved GitHub sign-in, in `.cargo/config.toml` (or with
`CARGO_NET_GIT_FETCH_WITH_CLI=true`):

```toml
[net]
git-fetch-with-cli = true
```

## Using the widget in an app

The widget draws the plot and its controls. The host draws the panel around it and passes in:
- the dataset and a `PlotTheme`,
- `WaveChrome`, the colours for text, accents and borders,
- a `ControlSink`, where the widget records the ids and places of its controls,
- a `Placement` (docked, floating, own window, full page, closed) when the view moves.

## Checks

Every change passes:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo xtask layers
cargo xtask ui-components
cargo xtask headers
cargo xtask brand-check
cargo check --target wasm32-unknown-unknown -p ferrowave-egui -p ferrowave-raw -p ferrowave-vcd -p ferrowave-fst
```

GitHub runs the same checks on every push (`.github/workflows/check.yml`).
