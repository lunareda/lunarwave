# FerroWave

FerroWave is a pure-Rust waveform library and viewer for circuit simulation results, from the
FerroEDA project. It reads SPICE `.raw` files (Binary and ASCII), plots them, measures them and
exports SVG and PNG. FerroSchem uses it for its waveform viewer.

License: **GPL-3.0-or-later** (see `LICENSE` and `NOTICE`).

## Crates

| Crate | What it holds | Depends on |
|---|---|---|
| `ferrowave` | The dataset model, trace expressions, measurements, spectrum, plot layout and the SVG and PNG renderer | nothing else in FerroWave, no UI |
| `ferrowave-raw` | A bounded reader for SPICE `.raw` files, whole or streamed, with signal filtering and min-max downsampling that keeps narrow spikes | `ferrowave` |
| `ferrowave-egui` | The interactive viewer widget for egui: plot, cursors, notes, menus, overview strip, analysis tabs and saved views | `ferrowave`, egui |

Planned next: a standalone FerroWave app, and VCD and FST readers.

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
cargo check --target wasm32-unknown-unknown -p ferrowave-egui
```

GitHub runs the same checks on every push (`.github/workflows/check.yml`).
