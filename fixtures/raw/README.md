# Real `.raw` fixtures

Simulator output for small circuits, used by the tests that read real files. `make.sh` regenerates
them from the netlists here with ngspice 42; dates in the headers change, nothing else should.

| File | Circuit | What it covers |
|---|---|---|
| `rc_tran_binary.raw` | `rc.cir`: 1 kΩ and 1 µF driven by a 1 V step | transient, time constant 1 ms |
| `rlc_ac_binary.raw`, `rlc_ac_ascii.raw` | `rlc.cir`: 50 Ω, 1 mH, 1 µF low-pass | AC sweep, complex values, log X axis |
| `diode_dc_binary.raw`, `diode_dc_ascii.raw` | `diode.cir`: a diode behind 10 Ω | DC sweep |
| `multi_binary.raw`, `multi_ascii.raw` | `multi.cir`: an RC network | operating point, transient and AC in one file |
| `sweep_binary.raw` | `sweep.cir`: the RC step with 500 Ω, 1 kΩ and 2 kΩ | three runs of one analysis in one file |
| `logic_tran_binary.raw` | `logic.cir`: three square waves counting in binary | logic lanes and buses |
