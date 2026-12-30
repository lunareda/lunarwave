<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<div align="center">

<img src=".github/readme/logo.svg" width="112" alt="">

# LunarWave

**High-performance waveform analysis for analog, digital and mixed-signal design.**

Open SPICE `.raw`, VCD and FST files. Compare runs, measure timing and inspect frequency response.<br>
Use the desktop viewer, automate plots from the command line or embed the Rust libraries in your own application.

[![Checks](https://github.com/lunareda/lunarwave/actions/workflows/check.yml/badge.svg?branch=main)](https://github.com/lunareda/lunarwave/actions/workflows/check.yml)
[![Version](https://img.shields.io/github/v/tag/lunareda/lunarwave?label=version&color=fabd2f)](https://github.com/lunareda/lunarwave/tags)
[![Licence: GPL-3.0-or-later](https://img.shields.io/badge/licence-GPL--3.0--or--later-fabd2f)](LICENSE)

[Guide](https://docs.lunareda.org/guides/lunarwave/) ·
[LunarSchem](https://github.com/lunareda/lunarschem) ·
[Report a problem](https://github.com/lunareda/lunarwave/issues)

<img src=".github/readme/transient.webp" width="960" alt="The LunarWave window with the step response of an RC circuit: its input and output over time, two cursors with their readouts, and the list of signals">

</div>

LunarWave is the waveform viewer in [LunarSchem](https://github.com/lunareda/lunarschem).
It also opens results from ngspice and digital simulators as a standalone application.

## Compare and measure waveforms

- **Align analog and digital signals.** Follow a logic transition and the voltage it controls on the same time axis.
- **Measure a response.** Use two cursors to read differences and slopes. Calculate rise times, statistics,
  spectra and expressions such as `v(out) - v(in)`.
- **Compare sweeps and corners.** Overlay runs, toggle individual traces and inspect gain and phase on a Bode plot.
- **Follow a running simulation.** New samples appear as the file grows, preserving your zoom and cursors.
- **Compare files.** Overlay two result files to see what changed between design revisions.
- **Reopen a saved view.** LunarWave stores signals, panes, cursors and notes beside the results file.
- **Export results.** Save plots as SVG or PNG and data as CSV from the window or command line.
- **Inspect large traces.** Narrow spikes stay visible when you zoom out. The readers report errors for damaged files.

<table>
  <tr>
    <td width="50%"><img src=".github/readme/sweep.webp" alt="The output of a circuit with three resistor values, drawn over each other"><br><sub>The runs of a sweep, laid over each other</sub></td>
    <td width="50%"><img src=".github/readme/ac.webp" alt="A Bode plot in the light theme, with the magnitude and phase of three signals"><br><sub>A Bode plot, in the light theme</sub></td>
  </tr>
</table>

## Get it

Every [LunarSchem download](https://github.com/lunareda/lunarschem/releases/latest) includes LunarWave.
To install the standalone viewer from source, use [Rust](https://rustup.rs) 1.85 or newer.

```sh
cargo install --git https://github.com/lunareda/lunarwave lunarwave-app
```

## Use it

```sh
lunarwave out.raw other.raw                                  # open files, one tab each
lunarwave info out.raw                                       # list the plots and signals
lunarwave render out.raw -s 'v(out)' -s 'v(in)' --stack -o plot.png
lunarwave render run.vcd -s tb.dut.count -o lanes.svg        # digital signals draw as lanes
```

In the window, open files from the File menu or drop them on it. <kbd>Ctrl</kbd>+<kbd>R</kbd> reads a file again.
The [guide](https://docs.lunareda.org/guides/lunarwave/) covers the viewer's tools and keys.

## Try a comparison

In LunarSchem, run the [two-stage op-amp](https://github.com/lunareda/lunarschem-examples/tree/main/two-stage-opamp)
with its original compensation capacitor, then repeat with a smaller one. Overlay the step responses
and use the cursors to compare overshoot and settling time. The [measurement guide](https://docs.lunareda.org/guides/lunarwave/#measure-with-cursors)
shows how to read the same interval across several runs.

## Use it in your own program

| Crate | What it holds |
| :--- | :--- |
| [`lunarwave`](crates/lunarwave) | The dataset model, expressions, measurements, spectrum, plot layout and the SVG and PNG renderer. No UI |
| [`lunarwave-raw`](crates/lunarwave-raw) | Reader for SPICE `.raw` files, whole or streamed |
| [`lunarwave-vcd`](crates/lunarwave-vcd) | Reader for VCD files |
| [`lunarwave-fst`](crates/lunarwave-fst) | Reader for FST files. It holds a patched copy of the `fst-reader` crate (see [`ATTRIBUTION.md`](ATTRIBUTION.md)) |
| [`lunarwave-egui`](crates/lunarwave-egui) | The interactive viewer as an egui widget |

Every crate in the table also compiles for the browser (`wasm32-unknown-unknown`). Depend on a tag:

```toml
[dependencies]
lunarwave = { git = "https://github.com/lunareda/lunarwave", tag = "v0.6.4" }
lunarwave-raw = { git = "https://github.com/lunareda/lunarwave", tag = "v0.6.4" }
```

The widget draws the plot and its controls; your app draws the panel around it. It passes in the dataset and a `PlotTheme`,
the colours for text and borders (`WaveChrome`), a `ControlSink` that records where the controls are, and a `Placement`
(docked, floating, own window, full page or closed) when the view moves.

## Project direction

LunarWave's role in the [LunarEDA roadmap](https://github.com/lunareda/.github/blob/main/ROADMAP.md)
is to make design comparisons easy to verify. We're starting with long simulations and large traces.
We want designers to be able to trace a reported change in performance back to the waveform and
operating conditions that produced it.

## Contributing

Bug reports and fixes are welcome. [`AGENTS.md`](AGENTS.md) holds the rules of the code, for people and agents alike. Every
change passes these checks, which GitHub runs again on every pull request into `main`:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo xtask layers && cargo xtask ui-components && cargo xtask headers && cargo xtask brand-check
cargo check --target wasm32-unknown-unknown -p lunarwave-egui -p lunarwave-raw -p lunarwave-vcd -p lunarwave-fst
```

## Licence

LunarWave is free software under [GPL-3.0-or-later](LICENSE); see [`NOTICE`](NOTICE) and [`ATTRIBUTION.md`](ATTRIBUTION.md)
for the work it builds on. The LunarEDA names and logos follow the [trademark policy](TRADEMARK.md).

<div align="center"><br><sub>Part of <a href="https://github.com/lunareda">LunarEDA</a>:
<a href="https://github.com/lunareda/lunarschem">LunarSchem</a> · <b>LunarWave</b> ·
<a href="https://github.com/lunareda/lunarlayout">LunarLayout</a></sub></div>
