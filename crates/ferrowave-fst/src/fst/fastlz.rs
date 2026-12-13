// SPDX-License-Identifier: GPL-3.0-or-later
// Patched copy of fst-reader 0.17.1; the original notice follows.
// Copyright 2023 The Regents of the University of California
// Copyright 2024 Cornell University
// released under BSD 3-Clause License
// author: Kevin Laeufer <laeufer@cornell.edu>
//
// Simple Rust implementation of FastLZ: https://github.com/ariya/FastLZ
// Currently only reading is supported!

use super::io::{ReadResult, ReaderError, read_bytes, read_u8};
use std::io::{Read, Seek, SeekFrom};

// Patched: the output may not grow past `output_size_hint` (the length the file gives for it),
// match distances that point before the start of the output and unknown levels are errors, and
// all arithmetic on file values is checked, so a damaged block cannot panic or run away.
pub(crate) fn decompress(
    input: &mut (impl Read + Seek),
    input_len: usize,
    output_size_hint: usize,
) -> ReadResult<Vec<u8>> {
    let mut out = Vec::new();

    let header = read_u8(input)?;
    let level = (header >> 5) + 1;
    // go back to header which is actually the first op code!
    input.seek(SeekFrom::Current(-1))?;

    match level {
        1 => decompress_level1(input, input_len, output_size_hint, &mut out)?,
        2 => decompress_level2(input, input_len, output_size_hint, &mut out)?,
        _ => return Err(damaged()),
    };
    Ok(out)
}

fn damaged() -> ReaderError {
    ReaderError::Damaged("a FastLZ block is damaged")
}

/// Where a match starts: `back` bytes before the end of `out`, or an error.
fn match_start(out: &[u8], back: usize) -> ReadResult<usize> {
    out.len()
        .checked_sub(back)
        .and_then(|v| v.checked_sub(1))
        .ok_or_else(damaged)
}

fn decompress_level1(
    input: &mut impl Read,
    input_len: usize,
    max_out: usize,
    out: &mut Vec<u8>,
) -> ReadResult<()> {
    let mut read_count: usize = 0;

    while read_count < input_len {
        let byte0 = read_u8(input)?;
        read_count += 1;
        // long or short match
        if byte0 >= 32 {
            let mut length = (byte0 >> 5) as usize + 2;
            let offset = 256 * ((byte0 & 0x1f) as usize);
            // long run (i.e. type == 7)
            if length == 7 + 2 {
                length += read_u8(input)? as usize;
                read_count += 1;
            }
            let adjust = read_u8(input)? as usize; // offset adjustment
            read_count += 1;
            let start = match_start(out, offset + adjust)?;
            copy_match(out, start, length, max_out)?;
        } else {
            literal_run(input, byte0, &mut read_count, max_out, out)?;
        }
    }
    Ok(())
}

const MAX_L2_DISTANCE: usize = 8191;

fn decompress_level2(
    input: &mut impl Read,
    input_len: usize,
    max_out: usize,
    out: &mut Vec<u8>,
) -> ReadResult<()> {
    let mut read_count: usize = 0;
    let mut byte0 = read_u8(input)? & 0x1f; // remove header for first read
    read_count += 1;

    loop {
        // long or short match
        if byte0 >= 32 {
            let mut length = (byte0 >> 5) as usize + 2;
            let offset = 256 * ((byte0 & 0x1f) as usize);
            // long run (i.e. type == 7)
            if length == 7 + 2 {
                // lvl 2: read length until we get to a non 0xff byte
                loop {
                    let code = read_u8(input)?;
                    read_count = read_count.saturating_add(1);
                    length = length.saturating_add(code as usize);
                    if length > max_out {
                        return Err(damaged());
                    }
                    if code != 255 {
                        break;
                    }
                }
            }
            let offset_code = read_u8(input)?;
            read_count = read_count.saturating_add(1);
            // lvl 2: match from 16-bit distance
            let back = if offset_code == 255 && byte0 & 0x1f == 31 {
                let lvl2_offset_high = (read_u8(input)? as usize) << 8;
                let lvl2_offset = lvl2_offset_high + read_u8(input)? as usize;
                read_count = read_count.saturating_add(2);
                lvl2_offset + MAX_L2_DISTANCE
            } else {
                offset + offset_code as usize
            };
            let start = match_start(out, back)?;
            copy_match(out, start, length, max_out)?;
        } else {
            literal_run(input, byte0, &mut read_count, max_out, out)?;
        }

        // exit the loop
        if read_count >= input_len {
            break;
        }

        // load next instruction
        byte0 = read_u8(input)?;
        read_count = read_count.saturating_add(1);
    }
    Ok(())
}

#[inline]
fn literal_run(
    input: &mut impl Read,
    byte0: u8,
    read_count: &mut usize,
    max_out: usize,
    out: &mut Vec<u8>,
) -> ReadResult<()> {
    let run_length = (1 + byte0) as usize;
    if out.len().saturating_add(run_length) > max_out {
        return Err(damaged());
    }
    let mut bytes = read_bytes(input, run_length)?;
    *read_count = read_count.saturating_add(run_length);
    out.append(&mut bytes);
    Ok(())
}

#[inline]
fn copy_match(out: &mut Vec<u8>, start: usize, length: usize, max_out: usize) -> ReadResult<()> {
    if out.len().saturating_add(length) > max_out {
        return Err(damaged());
    }
    // `start` is before the end of `out`, and every byte pushed moves the end on, so each read
    // below is in range; `get` keeps that from depending on the reasoning.
    for ii in start..start + length {
        let byte = *out.get(ii).ok_or_else(damaged)?;
        out.push(byte);
    }
    Ok(())
}
