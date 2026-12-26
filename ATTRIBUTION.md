# Attribution

LunarWave's code was written for the LunarEDA project, apart from the rows below. It came from
LunarSchem (`lunareda/lunarschem`, same licence), where it was first written.

When code or file-format rules are ported from another project, add a row here with the area, the
source project and file, its licence and what was ported.

| Area | Source | Files | Licence | Notes |
|---|---|---|---|---|
| FST file decoding | `fst-reader` 0.17.1 by Kevin Laeufer (https://github.com/ekiwi/fst-reader), copyright The Regents of the University of California and Cornell University | `crates/lunarwave-fst/src/fst/` (`fastlz.rs`, `io.rs`, `reader.rs`, `types.rs`); licence text in `crates/lunarwave-fst/LICENSE-fst-reader` | BSD-3-Clause | Copied and patched: code only the original's tests used, reading incomplete files from a side file, the time table and the signal filters are left out; every size read from the file is capped before memory is set aside; every panic, assertion and unchecked index on damaged input returns an error; attributes the original stopped on are passed on as comments. Each change carries a "Patched" comment. Its dependencies `lz4_flex` (MIT), `miniz_oxide` (MIT, Zlib or Apache-2.0) and `num_enum` (BSD-3-Clause, MIT or Apache-2.0) are used as published. |
| LunarWave mark in the app | LunarEDA website (`lunareda/lunareda.org`) | `public/brand/lunarwave.svg`, redrawn in `apps/lunarwave/src/brand.rs` | LunarEDA brand and trademark policy (`TRADEMARK.md`) | LunarEDA's own product mark; forks replace it as the trademark policy says. |
