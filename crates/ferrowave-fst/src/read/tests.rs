// SPDX-License-Identifier: GPL-3.0-or-later
//! The reader itself, without the guard that turns a panic into an error: damaged files must give
//! an error, so any panic left in the patched copy fails these tests.

use super::{check_wrapper, read};

const FILES: [&[u8]; 4] = [
    include_bytes!("../../../../fixtures/digital/counter.fst"),
    include_bytes!("../../../../fixtures/digital/writer-zlib.fst"),
    include_bytes!("../../../../fixtures/digital/writer-fastlz.fst"),
    include_bytes!("../../../../fixtures/digital/writer-lz4-wrapped.fst"),
];

fn try_read(bytes: &[u8]) {
    if check_wrapper(bytes).is_ok() {
        let _ = read(bytes);
    }
}

#[test]
fn every_flipped_byte_reads_or_gives_an_error() {
    for file in FILES {
        for at in 0..file.len() {
            for flip in [0x01_u8, 0x80, 0xff] {
                let mut bad = file.to_vec();
                if let Some(b) = bad.get_mut(at) {
                    *b ^= flip;
                }
                try_read(&bad);
            }
        }
    }
}

#[test]
fn random_damage_reads_or_gives_an_error() {
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for file in FILES {
        for _ in 0..2_000 {
            let mut bad = file.to_vec();
            for _ in 0..1 + next() % 6 {
                let at = (next() % bad.len() as u64) as usize;
                if let Some(b) = bad.get_mut(at) {
                    *b = next() as u8;
                }
            }
            if next() % 4 == 0 {
                bad.truncate((next() % bad.len() as u64) as usize);
            }
            try_read(&bad);
        }
    }
}
