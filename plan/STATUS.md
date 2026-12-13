# FerroWave status

## Where it stands (2026-12-13)
- Imported from FerroSchem at `127d8f9` (branch `refactor/ferrowave-split`): `ferrowave`,
  `ferrowave-raw`, `ferrowave-egui`. FerroSchem still builds them from its own copy until it
  switches to the git dependency.
- Checks: format, lints, tests, layers, UI components, headers, brand check and the browser
  build, locally and on GitHub.
- Source grouped into folders by area (`model/`, `expr/`, `analysis/`, `layout/`, `render/` in
  `ferrowave`; `state/`, `paint/`, `interact/`, `menus/`, `analysis/`, `spec/` in
  `ferrowave-egui`). Every test now lives in a crate's `tests/` folder and uses the public API.
- Tested on its own (2026-12-13), with no FerroSchem in the build: every check from a clean
  clone; real simulator files in `fixtures/raw` read the same whole and streamed and match the
  circuits; about 1.6 million reads of damaged copies with no crash; a 1 million point file keeps
  its narrow spikes when downsampled; the viewer drawn and used frame by frame on every real
  plot; and plots, specs, CSV, measurements, spectra and saved views byte for byte the same as
  FerroSchem's copies at `127d8f9`. The browser build links and renders the same SVG and CSV as
  the desktop build; it was not opened in a browser.
- Tag `v0.1.0`: the first one FerroSchem will depend on, made on GitHub once Loki says so.

## Next (FerroSchem's `plan/ferrowave-split.md`)
1. FerroSchem switches to the git dependency pinned to `v0.1.0` and drops its own copies (step 5).
2. The standalone FerroWave app in `apps/ferrowave`: open a `.raw` file, view, measure, export
   (step 6, tag `v0.2.0`). It brings `WaveEvent`, the list of actions a host performs.
3. VCD reader `ferrowave-vcd` (step 7) and FST reader `ferrowave-fst` (step 8).
4. FerroSchem's `wave.load` uses all three readers (step 9).

## Not checked by hand
The viewer after the move, in FerroSchem's desktop app and web build.
