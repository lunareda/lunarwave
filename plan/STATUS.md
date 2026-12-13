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
- Tag `v0.1.0`: the first one FerroSchem will depend on. Held until FerroWave is tested on its
  own: a clean clone, real `.raw` files in a small example app on the web build, damaged inputs,
  and plots and exports compared with FerroSchem's copies.

## Next (FerroSchem's `plan/ferrowave-split.md`)
1. FerroSchem switches to the git dependency pinned to `v0.1.0` and drops its own copies (step 5).
2. The standalone FerroWave app in `apps/ferrowave`: open a `.raw` file, view, measure, export
   (step 6, tag `v0.2.0`). It brings `WaveEvent`, the list of actions a host performs.
3. VCD reader `ferrowave-vcd` (step 7) and FST reader `ferrowave-fst` (step 8).
4. FerroSchem's `wave.load` uses all three readers (step 9).

## Not checked by hand
The viewer after the move, in FerroSchem's desktop app and web build.
