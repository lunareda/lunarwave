# Real digital fixtures

Value change dumps of one small design, used by the tests of the VCD and FST readers.
`make.sh` regenerates them from `counter.v` with Icarus Verilog 12; dates in the headers change,
nothing else should.

| File | What it covers |
|---|---|
| `counter.vcd` | VCD text: two scopes, a 4-bit counter, an 8-bit bus that is undriven (z) and unknown (x), three signals the counter shares with the testbench (aliases), and a real ramp |
| `counter.fst` | The same run as FST, so both readers can be checked to give the same traces |
| `writer-zlib.fst` | Written by the reference FST writer library (the C code in the `fst-sys` crate): two scopes, a 1-bit clock and its alias, an 8-bit bus with z and x, a 70-bit vector, a real ramp, a text variable, an environment attribute and a source attribute, 3000 time steps in three data blocks, value changes packed with zlib |
| `writer-fastlz.fst` | The same, with value changes packed with FastLZ |
| `writer-lz4-wrapped.fst` | The same, packed with LZ4, and the whole file wrapped in gzip |

The three writer files were made with a small program against that library: each file's
hierarchy compressed, its pack type set and, for the last, repacking on close turned on. All
three must give the same traces.
