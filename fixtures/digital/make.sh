#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Regenerate the digital fixtures from counter.v with Icarus Verilog (an open-source simulator).
# One run writes counter.vcd and a second identical run writes counter.fst, so the two files
# hold the same traces.
set -eu
cd "$(dirname "$0")"
iverilog -DDUMPFILE='"counter.vcd"' -o tmp_counter.vvp counter.v
vvp -n tmp_counter.vvp > /dev/null
iverilog -DDUMPFILE='"counter.fst"' -o tmp_counter.vvp counter.v
vvp -n tmp_counter.vvp -fst > /dev/null
rm tmp_counter.vvp
