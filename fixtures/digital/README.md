# Real digital fixtures

Value change dumps of one small design, used by the tests of the VCD and FST readers.
`make.sh` regenerates them from `counter.v` with Icarus Verilog 12; dates in the headers change,
nothing else should.

| File | What it covers |
|---|---|
| `counter.vcd` | VCD text: two scopes, a 4-bit counter, an 8-bit bus that is undriven (z) and unknown (x), three signals the counter shares with the testbench (aliases), and a real ramp |
| `counter.fst` | The same run as FST, so both readers can be checked to give the same traces |
