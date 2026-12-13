#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Regenerate the .raw fixtures from the netlists here with ngspice (an open-source simulator).
# Each netlist writes a file per format; only the files listed in README.md are kept.
set -eu
cd "$(dirname "$0")"
for c in rc rlc diode multi sweep logic; do
    for ft in ascii binary; do
        sed "s/FT/$ft/g" "$c.cir" > "tmp_$c.cir"
        ngspice -b "tmp_$c.cir" > /dev/null
        rm "tmp_$c.cir"
    done
done
rm -f rc_tran_ascii.raw sweep_ascii.raw logic_tran_ascii.raw
