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
- Step 6 built (2026-12-13), workspace version 0.2.0: the standalone app in `apps/ferrowave`
  (package `ferrowave-app`, program `ferrowave`). Tabs, open by dialog, drop and command line,
  recent files, overlay of another file, follow a file as it is rewritten (appends new samples
  and keeps the view; a failed read keeps the last good data), saved views beside each file,
  SVG, PNG and CSV export, six themes and text size, `ferrowave render` and `ferrowave info`.
  The widget gained the pieces a host draws around the plot, all additive so v0.1.0 users
  build unchanged: `WaveEvent` and `show_toolbar`, the signal browser grouped by hierarchy,
  the side panel with its tabs, cursor readouts, the operating point table and the axis form.
  Tested frame by frame without a screen on every real file; pictures of the main views come
  from `cargo run -p ferrowave-app --example screenshots`. Not yet opened in a real window on
  a desktop. Tag `v0.2.0` waits for Loki.

## Next (FerroSchem's `plan/ferrowave-split.md`)
1. FerroSchem switches to the git dependency pinned to `v0.1.0` and drops its own copies (step 5).
2. Tag `v0.2.0` for the app once Loki says so (step 6).
3. VCD reader `ferrowave-vcd` (step 7) and FST reader `ferrowave-fst` (step 8).
4. FerroSchem's `wave.load` uses all three readers (step 9).

## Not checked by hand
The viewer after the move, in FerroSchem's desktop app and web build. The standalone app in a
real window: native file dialogs, drag and drop, window title and saving settings on exit.

## Later
- The app in a browser (plan step 6 lists a web build as later).
- "Open in FerroWave" from FerroSchem.
- Legend entries of a sweep repeat the plot's name for every run; naming them by run would
  read better.
