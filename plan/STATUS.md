# LunarWave status

## README and the LunarEDA roadmap

Updated `README.md` to highlight waveform comparisons and link to the LunarEDA 2027–2028 roadmap.

## 0.6.4 (2026-12-29): X-Y panes in use, and dashed lines
- Zoom (wheel, pinch, box, `+`/`-`) and pan (drag, sideways scroll, `[`/`]`) in an X-Y pane act on the pane's own horizontal
  axis (`PaneSpec::own_x_range`). They changed the hidden time range, which took parts of the curve away. Fit, undo and a
  double click on the axis work on it, too. The time range is still set by the time panes, the overview strip and the X axis
  dialog.
- The pointer in an X-Y pane reads the curve next to it: both values and the time (`LayoutPane::nearest_on_curve`). It was
  read as a time before, which gave no values or wrong ones. A cursor set there takes the time of the curve. Cursor lines and
  notes are not drawn over X-Y panes any more, where their place on the time axis means nothing.
- An X-Y pane draws every corner on show; it drew only the active one.
- A dashed line longer than 60,000 points is drawn solid. Drawing each dash of a thousand pulses took 85 ms a frame, now 2 ms.
- *Checked:* workspace tests, clippy, `xtask` checks; 924 random X-Y zooms down to a billionth of the curve, within 0.5 pixels
  of the exact curve; plots that are not zoomed give the same SVG as before; LunarSchem's 614 interface tests; on screen in
  its desktop app on macOS. *Not checked:* Linux, Windows, a browser, a phone. LunarSchem pins tag `v0.6.4`.

## 0.6.4 (2026-12-29): zoomed plots
- A line reaches both sides of a zoomed view. Samples outside the view were dropped before the line was drawn, so it ended at
  the last sample inside, and a view between two samples was empty (`samples_in_view` in `layout/project.rs`).
- With vertical zoom a line keeps its slope. Points above or below the view were moved onto its border. They keep their place
  now, and the app, the SVG and the PNG clip the line.
- The automatic vertical range counts the values at the two sides of the view, too.
- An X-Y curve of a long run keeps its shape. Above four points per pixel of width only every n-th sample was drawn, which lost
  the edges of a fast signal. Now only the parts that reach no new pixel are left out (`layout/thin.rs`), and a line can have
  gaps (`LayoutPolyline::lines`). With a zoomed time axis the curve also begins and ends at the sides of the view.
- *Checked:* workspace tests, clippy, `xtask` checks; 2800 random views against the exact curve (rising and falling X, a
  hysteresis loop, several sweeps in one trace, gaps, log axes); plots that are not zoomed give the same SVG as before; X-Y
  curves of up to 200,000 samples within 1.4 pixels of the exact curve; on screen in LunarSchem's desktop app on macOS. A plot of 10 million points takes 57 ms, 45 ms before. An X-Y
  curve of 1 million samples takes 9 ms, 4 ms before.
  *Not checked:* Linux, Windows, a browser, a phone. LunarSchem pins tag `v0.6.4`.

## 0.6.3 (2026-12-27): live-results signal selection and vertical zoom on digital logic lanes
- Includes `0.6.2` vertical zoom/pan on digital logic lanes together with `6e530a5` (re-selecting starting signals while
  live results arrive). LunarSchem pins tag `v0.6.3`.

## 0.6.2 (2026-12-27): vertical zoom and pan on digital logic lanes
- Logic-lane panes now map lanes onto `y_range` in lane-index coordinates (default up to 30 px per lane, down to 8 px when
  zoomed out), so left-axis pinch/scroll zoom, Shift+scroll, box-zoom, vertical pan, and Fit work on digital panes just as
  on analog panes.
- Double-clicking the left Y-axis on a logic-lane pane resets `y_range` instead of opening the numeric analog axis dialog.
- Clipped lane waveforms, labels, readouts, and drag-reorder hit rects to pane bounds, and skipped off-screen lanes in
  SVG/PNG export.
- *Checked:* `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`,
  `xtask layers`, `ui-components`, `headers`, `brand-check`, and live testing in LunarSchem desktop on macOS.
  *Not checked:* Linux, Windows, browser, phone. LunarSchem pins tag `v0.6.2`.

## After 0.6.1 (2026-12-27): every command and option of the program tested
25 scripted runs on Linux on the fixtures. `render --help` and `info --help` show the help, a mistyped command is an error
(it opened a window), and `render` refuses to write over its input. *Not checked:* macOS, Windows.
- The signals a new result starts with are chosen again while results arrive, as long as nobody changed them. An output that
  was still at rest in the first results was left out in LunarSchem. LunarSchem gets it with a new tag.

## 0.6.1 (2026-12-27): axis labels, lane names and readouts, found while running the LunarSchem examples
- Ticks on a narrow range far from zero have as many decimals as tell them apart (`1.79785V`, `1.79786V`).
  The values under the pointer, at the cursors and in the statistics get the figures their range needs, too
  (`1.797862V`, not `1.8V`).
- The column left of the lanes grows with the longest name, up to 35 % of the plot. A longer name is shortened in
  its middle, and the pointer shows it whole. On a phone, where the labels are inside the plot, lanes have names too.
- *Checked:* workspace tests, clippy, `xtask` checks, and on screen in LunarSchem's desktop app on Linux.
  *Not checked:* macOS, Windows, a browser, a phone. LunarSchem needs tag `v0.6.1`.

## 0.6.0 (2026-12-26): the name is LunarWave
FerroSignal (first FerroWave) is LunarWave, FerroSchem is LunarSchem, FerroLayout is LunarLayout and
FerroMicro is LunarEDA: another project already used the old family name. The repository, the crates, the
program, the names on screen and the icon changed. A view saved as `NAME.raw.ferrosignal.json` or
`NAME.raw.ferrowave.json` still opens and is saved again as `NAME.raw.lunarwave.json`. The app starts
with fresh settings and an empty list of recent files. LunarSchem needs tag `v0.6.0`.

## 0.5.2 (2026-12-26): limits for large circuits
4 GiB raw files (64 MiB in a browser), 8 GiB streamed, 65,536 plots, 50 million points per signal. The
streaming reader no longer reserves memory from the header's claimed point count. Beyond 24 plots the
viewer offers the rest in its plot list instead of as chips (`MAX_PLOT_CHIPS`).

## Where it stands (2026-12-13)
- Imported from LunarSchem at `127d8f9` (branch `refactor/lunarwave-split`): `lunarwave`,
  `lunarwave-raw`, `lunarwave-egui`. LunarSchem still builds them from its own copy until it
  switches to the git dependency.
- Checks: format, lints, tests, layers, UI components, headers, brand check and the browser
  build, locally and on GitHub.
- Source grouped into folders by area (`model/`, `expr/`, `analysis/`, `layout/`, `render/` in
  `lunarwave`; `state/`, `paint/`, `interact/`, `menus/`, `analysis/`, `spec/` in
  `lunarwave-egui`). Every test now lives in a crate's `tests/` folder and uses the public API.
- Tested on its own (2026-12-13), with no LunarSchem in the build: every check from a clean
  clone; real simulator files in `fixtures/raw` read the same whole and streamed and match the
  circuits; about 1.6 million reads of damaged copies with no crash; a 1 million point file keeps
  its narrow spikes when downsampled; the viewer drawn and used frame by frame on every real
  plot; and plots, specs, CSV, measurements, spectra and saved views byte for byte the same as
  LunarSchem's copies at `127d8f9`. The browser build links and renders the same SVG and CSV as
  the desktop build; it was not opened in a browser.
- Tag `v0.1.0`: the first one LunarSchem will depend on, made on GitHub once Loki says so.
- Step 6 built (2026-12-13), workspace version 0.2.0: the standalone app in `apps/lunarwave`
  (package `lunarwave-app`, program `lunarwave`). Tabs, open by dialog, drop and command line,
  recent files, overlay of another file, follow a file as it is rewritten (appends new samples
  and keeps the view; a failed read keeps the last good data), saved views beside each file,
  SVG, PNG and CSV export, six themes and text size, `lunarwave render` and `lunarwave info`.
  The widget gained the pieces a host draws around the plot, all additive so v0.1.0 users
  build unchanged: `WaveEvent` and `show_toolbar`, the signal browser grouped by hierarchy,
  the side panel with its tabs, cursor readouts, the operating point table and the axis form.
  Tested frame by frame without a screen on every real file; pictures of the main views come
  from `cargo run -p lunarwave-app --example screenshots`. Not yet opened in a real window on
  a desktop. Tagged `v0.2.0` by Loki.
- Step 7 built (2026-12-13) on branch `feat/vcd-fst-readers`, workspace version 0.3.0: the VCD
  reader `lunarwave-vcd`. A plot now has optional digital groups (`Plot::digital`, one per
  scope, each trace named by its full path such as `tb.dut.count`), left out of saved JSON when
  empty so older saved data loads as before. `lunarwave::model::dump::DumpBuilder` turns scopes,
  variables and value changes into a plot and keeps the limits on variables, width, scope depth
  and stored changes, so the FST reader can fill the same builder. Real variables become
  analogue signals held between changes. The viewer lists digital traces in the signal browser
  and puts them in logic lanes (they are skipped in analogue and X-Y panes); a dump's first view
  is its real signals in a pane with up to 12 digital traces in lanes below. The app opens
  `.vcd` files, also by their first bytes, and `render` and `info` handle them. Fixtures in
  `fixtures/digital` come from Icarus Verilog.
- Step 8 built (2026-12-13) on the same branch: the FST reader `lunarwave-fst`. Published
  `fst-reader` 0.17.1 aborts the process on some damaged files (it sets aside memory by sizes
  read from the file) and stops with a panic on others, including an environment attribute that
  the reference writer emits. Loki chose a patched copy: it lives in
  `crates/lunarwave-fst/src/fst`, recorded in ATTRIBUTION.md, with every size capped, every
  panic an error and indexing refused by a lint. It fills the same `DumpBuilder` as the VCD
  reader, so the same run read from VCD and FST gives equal traces, and it builds for a browser
  too. Fixtures add three files from the reference FST writer (zlib, FastLZ, LZ4 in a gzip
  wrapper), which give equal traces. Tests read every byte flip and thousands of random
  damages of the four FST files with the panic guard off. The app opens `.fst` files, also by
  their first bytes.
- Steps 7 and 8 merged into `main` (2026-12-13, merge commit `4fde551`, Loki's yes) and tagged
  `v0.3.0` there by Loki. LunarSchem uses both readers from that tag (its step 9).
- Three viewer fixes (2026-12-14, branch `fix/release-bugs`, workspace version 0.3.1, not merged;
  ask Loki first): copying an AC plot as CSV gave nothing, and now writes magnitude in dB and
  phase in degrees per trace (the copy entry is greyed out when no trace is visible); runs of one
  analysis in one file, which shared a plot name, are numbered `(run 1)`, `(run 2)` as they are
  added to a dataset; grouping lanes into a bus orders the bits by the index in their names
  (`d[3]`, `d3`, `d_3`, `v(d3)`, highest first, bus named `d[3:0]`) and keeps the order on screen
  for other names, with "Reverse Bit Order" in the menu. LunarSchem takes them as tag `v0.3.1`.
- Fixes from LunarSchem's pre-release test (2026-12-22, workspace version 0.4.3, tagged
  `v0.4.3`): cursors, measurements and CSV read AC traces in dB and degrees; phase is drawn
  dashed; a new result shows outputs and changing nets before supplies and inner nodes
  (`state/default_traces.rs`); on phones nothing is drawn under the legend; the first colours of
  the warm themes are easier to tell apart.
- LunarWave mark in the app (2026-12-20, workspace version 0.4.2, tagged `v0.4.2`): the mark from
  the LunarEDA brand file `lunarwave.svg` is drawn as shapes (`apps/lunarwave/src/brand.rs`) at the
  left of the menu bar and beside the About heading, as LunarSchem now draws it on its Start page
  and waveform panel. Libraries unchanged; LunarSchem moves to the tag to stay in step.
- Viewer fixes from LunarSchem desktop testing (2026-12-20, workspace version 0.4.1, tagged
  `v0.4.1`): long legend entries wrap onto rows no taller than half the pane and long names are
  shortened in the middle with the full name on hover (`paint/mod.rs`); the Cursors tab lists
  every overlaid plot (each corner of a corner run) instead of the first; `1/ΔX` is shown only on
  a time axis (`analysis/drawer.rs`).
- Accessibility and waveform ergonomics pass (2026-12-14, workspace version 0.4.0, tagged
  `v0.4.0`):
  - **Phase 1 (Unified Undo/Redo & Drag-and-Drop):** `state/history.rs` (`ViewHistory` with
    64-step snapshots and 0.45 s gesture coalescing across traces, panes, zoom, pan, axes,
    cursors, measurements, and notes), `Ctrl+Z` / `Ctrl+Shift+Z` / `Ctrl+Y` and `Edit -> Undo /
    Redo`, legend chip and logic lane label drag-and-drop between/within panes or into gaps for
    new panes (modifier copy), drag from the signal browser, and text-scaled legend chip hit
    rectangles (`paint/mod.rs`).
  - **Phase 2 (Keyboard Navigation & Pane Manipulation):** plot focus tracking with accent ring,
    keyboard zoom/pan/pane/trace/cursor navigation (`+`/`-`, `[`/`]`, `1`..`9`, `G`, `L`, `H`,
    `Z` zoom-to-cursors, `Up`/`Down`, `Alt+Up`/`Alt+Down`, `/`, `?`), weighted `height_weight`
    pane resizing by divider drag or header drag-to-reorder, overview strip edge handles, Signal
    Browser keyboard selection, expression autocomplete chips, and `menus/shortcuts_help.rs`.
  - **Phase 3 (Core Accessibility):** `HighContrastLight`, `ColorblindDark`, and `ColorblindLight`
    palettes with WCAG AA contrast helpers (`PlotColor::contrast_ratio` / `contrasting_text`),
    automatic line-style cycling (`auto_line_styles`), `thick_traces`, `large_targets`, `X`/`Z`
    digital lane patterns and inline badges across egui/SVG/PNG, accessible canvas summary via
    `WidgetInfo`, and AccessKit support enabled on desktop (`lunarwave-app` and
    `lunarschem-desktop`).

## Renamed (2026-12-25)
The app got a new name at workspace version 0.5.0: the repository, the crates, the program and the
names on screen. It was renamed once more at 0.6.0, see the top of this file.

## Version 0.5.1 (2026-12-25)
The fixes below, released for LunarSchem. *Checked in LunarSchem's web app:* right-drag panning, the
context menu, legend focus with Backspace and undo, hiding from the colour swatch, box zoom and its
undo, and cursors inside a zoomed range.

## Usability and panning fixes (2026-12-25)
- **Panning and zooming (LunarSchem issue 36):** unlocked X panning past the full dataset span and
  immediate Y panning (including Bode phase right axis) without requiring a prior zoom; added
  `Right-drag` (matching LunarSchem and LunarLayout; stationary right-click still opens the context
  menu) and `Space + drag` alongside `Alt/Option + drag` and middle-drag, plus `Grab` cursor feedback,
  mid-drag pan takeover, and `Esc` to cancel box-zoom. Trackpad two-finger scroll now locks to its
  dominant axis so horizontal swipes pan X cleanly without zooming; wheel zoom uses symmetric
  exponential steps and supports right Y-axis zoom when hovering the right axis.
- **Shortcuts, cursors, and Signal Browser:** fixed `Shift + +` (`+` on QWERTY) to zoom X rather
  than Y (Y zoom is `Alt + +/-` or `Shift + =/-`), placed newly enabled A/B cursors at 25% / 75% of
  the visible range when zoomed in, kept hidden traces as dimmed legend chips so one click restores
  them, fixed `/` filter `Up/Down + Enter` toggling in the Signal Browser, added legend chip focus
  with `Delete`/`Backspace` trace removal (undoable via `Cmd/Ctrl+Z`), guarded plot keys when
  the axis dialog or shortcuts help is open, and updated shortcuts help with macOS `Cmd`/`Option`
  labels.
- **Standalone app:** put `"All supported files"` first in Open dialogs (`.raw`, `.vcd`, `.fst`),
  added `Ctrl+Tab` tab cycling on macOS, enabled Help → Shortcuts with no file open, and kept notes
  scrollable in the side drawer.
- *Checked:* `cargo fmt`, `cargo clippy --workspace --all-targets -D warnings`,
  `cargo test --workspace` (including 3 new regression tests), `cargo xtask` checks (`layers`,
  `ui-components`, `headers`, `brand-check`). *Not checked:* standalone desktop window by hand.

## Next (LunarSchem's `plan/lunarwave-split.md`)
Every step of the split is built: LunarSchem's step 9 (its `wave.load` command on tag `v0.3.0`)
is on LunarSchem's branch `feat/wave-load-vcd-fst`, waiting for Loki before it merges. Nothing in
LunarWave waits on it. When LunarWave changes next, LunarSchem moves its tag in one commit.

## Not checked by hand
The viewer after the move, in LunarSchem's desktop app and web build. The standalone app in a
real window: native file dialogs, drag and drop, window title and saving settings on exit.

## Later
- The app in a browser (plan step 6 lists a web build as later).
- "Open in LunarWave" from LunarSchem.
