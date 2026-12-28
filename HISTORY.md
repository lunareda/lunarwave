<!-- SPDX-License-Identifier: GPL-3.0-or-later -->

# LunarWave history

This file records the private development of LunarWave, first called FerroWave and then
FerroSignal, from 13 to 27 December 2026, before the repository went public. It is not updated;
the public git history continues from here. Dates are the dates of the commits in the private
repository (36 commits on `main` by 28 December).

## Overview

LunarWave is the waveform viewer of LunarEDA: a Rust library and a standalone app that read
SPICE raw files, VCD and FST, and draw them in panes with cursors, measurements, Bode plots and
logic lanes. LunarSchem builds it in through git tags of this repository. The license is
GPL-3.0-or-later.

## Timeline

### 13 December: split out of FerroSchem

- The viewer was imported from FerroSchem with its tests, grouped into folders by area, and held
  to FerroSchem's rules in CI.
- A standalone FerroWave app (plan step 6), the VCD reader and digital groups (step 7), and the
  FST reader with a patched copy of fst-reader (step 8).
- Viewer fixes: AC plots copied as CSV, numbered runs, and bus bit order. Tagged `v0.1.0` to
  `v0.3.0`.

### 14 to 15 December: accessibility

- Waveform accessibility, one undo and redo, drag and drop, and keyboard navigation (`v0.4.0`;
  `v0.3.1` on 14 December). The FerroWave mark as the window icon.

### 20 to 22 December: legend and cursors

- The legend wraps long names and the Cursors tab lists every corner (`v0.4.1`); the mark in the
  menu bar and About window (`v0.4.2`).
- AC cursors in dB, clearer default traces and a phone legend (`v0.4.3`, 22 December).

### 25 to 26 December: new names

- 25 December: FerroWave became FerroSignal, from FerroMicro. Freer panning, right-drag, removing
  traces from the legend, and shortcut fixes (`v0.5.0`, `v0.5.1`).
- 26 December: a trademark policy for the names and logos; limits large enough for large circuits
  (`v0.5.2`); FerroSignal became LunarWave, from LunarEDA (`v0.6.0`).

### 27 December: release fixes

- Fixes from testing every command line option; narrow axes and logic lanes labelled in full;
  values read with the figures their range needs (`v0.6.1`); vertical zoom and pan on logic lanes
  (`v0.6.2`); an output that moves late shown in a live result (`v0.6.3`). A new readme with
  pictures of the app.

## Before the public start

The history was tidied before the repository went public. Branches, tags, dates and commit
messages were kept. Commit ids changed, so a commit id quoted in an older file is not in the
public repository.

## State at the public start (28 December 2026)

- Version 0.6.3, the version LunarSchem 0.1.0 uses. Tags `v0.1.0` to `v0.6.3` are kept.
- No release workflow of its own yet; LunarSchem's installers carry the viewer.
