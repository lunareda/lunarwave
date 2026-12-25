// SPDX-License-Identifier: GPL-3.0-or-later
// Patched copy of fst-reader 0.17.1; the original notice follows.
// Copyright 2023 The Regents of the University of California
// Copyright 2024-2026 Cornell University
// released under BSD 3-Clause License
// author: Kevin Laeufer <laeufer@cornell.edu>
// Contains basic read and write operations for FST files.

use super::FstSignalValue;
use super::types::*;
use num_enum::{TryFromPrimitive, TryFromPrimitiveError};
use std::cmp::Ordering;
use std::io::{Read, Seek, SeekFrom};
use std::num::NonZeroU32;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ReaderError {
    #[error(
        "failed to read a null terminated string because it exceeds the expected size of {0} bytes.\n{1}"
    )]
    CStringTooLong(usize, String),
    #[error("failed to parse an enum table string: {0}\n{1}")]
    EnumTableString(String, String),
    #[error("failed to read leb128 integer, more than the expected {0} bits")]
    Leb128(u32),
    #[error("failed to parse an integer")]
    ParseInt(#[from] std::num::ParseIntError),
    #[error("failed to decompress with lz4")]
    Lz4Decompress(#[from] lz4_flex::block::DecompressError),
    #[error("failed to decompress with zlib")]
    ZLibDecompress(#[from] miniz_oxide::inflate::DecompressError),
    #[error("failed to parse a gzip header: {0}")]
    GZipHeader(String),
    #[error("failed to decompress gzip stream: {0}")]
    GZipBody(String),
    #[error("failed to decode string")]
    Utf8(#[from] std::str::Utf8Error),
    #[error("failed to decode string")]
    Utf8String(#[from] std::string::FromUtf8Error),
    #[error("I/O operation failed")]
    Io(#[from] std::io::Error),
    #[error("The FST file is still being compressed into its final GZIP wrapper.")]
    NotFinishedCompressing(),
    #[error("Unexpected block type")]
    BlockType(#[from] TryFromPrimitiveError<BlockType>),
    #[error("Unexpected file type")]
    FileType(#[from] TryFromPrimitiveError<FileType>),
    #[error("Unexpected vhdl variable type")]
    FstVhdlVarType(#[from] TryFromPrimitiveError<FstVhdlVarType>),
    #[error("Unexpected vhdl data type")]
    FstVhdlDataType(#[from] TryFromPrimitiveError<FstVhdlDataType>),
    #[error("Unexpected variable type")]
    FstVarType(#[from] TryFromPrimitiveError<FstVarType>),
    #[error("Unexpected scope type")]
    FstScopeType(#[from] TryFromPrimitiveError<FstScopeType>),
    #[error("Unexpected variable direction")]
    FstVarDirection(#[from] TryFromPrimitiveError<FstVarDirection>),
    #[error("Unexpected attribute type")]
    AttributeType(#[from] TryFromPrimitiveError<AttributeType>),
    #[error("Unexpected misc attribute type")]
    MiscType(#[from] TryFromPrimitiveError<MiscType>),
    #[error("Unexpected array type")]
    ArrayType(#[from] TryFromPrimitiveError<FstArrayType>),
    #[error("Unexpected sv enum type")]
    EnumType(#[from] TryFromPrimitiveError<FstEnumType>),
    #[error("Unexpected pack type")]
    PackType(#[from] TryFromPrimitiveError<FstPackType>),
    #[error("The FST file is incomplete: geometry block is missing.")]
    MissingGeometry(),
    #[error("The FST file is incomplete: hierarchy block is missing.")]
    MissingHierarchy(),
    // Patched: the two errors below replace the panics, assertions and unbounded allocations of
    // the original on damaged files.
    #[error("the FST file is damaged: {0}")]
    Damaged(&'static str),
    #[error("size limit exceeded: {0}")]
    Limit(&'static str),
}

/// Patched: the most bytes one block of the file may unpack to (64 MiB in a browser build).
pub(crate) const MAX_UNPACKED: usize = if cfg!(target_arch = "wasm32") {
    64 * 1024 * 1024
} else {
    512 * 1024 * 1024
};
/// Patched: the most a block may grow when unpacked. Deflate tops out near 1032 to 1 and LZ4
/// near 255 to 1, so a length past this is a damaged file, and nothing is set aside for it.
const MAX_UNPACK_RATIO: u64 = 1100;
/// Patched: the widest signal a file may declare, in bits.
pub(crate) const MAX_SIGNAL_BITS: u64 = ferrosignal::model::dump::MAX_DUMP_WIDTH as u64;
/// Patched: the most signals a file may declare.
pub(crate) const MAX_SIGNALS: u64 = ferrosignal::model::dump::MAX_DUMP_VARIABLES as u64;

/// Patched: a length read from the file, checked against [`MAX_UNPACKED`].
pub(crate) fn checked_len(len: u64) -> ReadResult<usize> {
    usize::try_from(len)
        .ok()
        .filter(|len| *len <= MAX_UNPACKED)
        .ok_or(ReaderError::Limit("an FST block is too large"))
}

/// Patched: the unpacked length of a block, checked against [`MAX_UNPACKED`] and against the
/// most its packed length could unpack to.
pub(crate) fn unpacked_len(uncompressed: u64, compressed: u64) -> ReadResult<usize> {
    let ceiling = compressed
        .saturating_mul(MAX_UNPACK_RATIO)
        .saturating_add(64);
    if uncompressed > ceiling {
        return Err(ReaderError::Damaged(
            "a block claims to unpack to more than it can",
        ));
    }
    checked_len(uncompressed)
}

/// Patched: `a - b` for lengths and offsets read from the file, or an error.
pub(crate) fn sub(a: u64, b: u64) -> ReadResult<u64> {
    a.checked_sub(b)
        .ok_or(ReaderError::Damaged("a length or offset is out of range"))
}

/// Patched: `a + b` for lengths and offsets read from the file, or an error.
pub(crate) fn add(a: u64, b: u64) -> ReadResult<u64> {
    a.checked_add(b)
        .ok_or(ReaderError::Damaged("a length or offset is out of range"))
}

pub type ReadResult<T> = Result<T, ReaderError>;

#[derive(Debug, Error)]
pub enum ReadSignalsError<E = ()> {
    #[error("Failed to read FST file.")]
    ReadError(#[from] ReaderError),
    #[error("The callback failed.")]
    CallbackError(E),
}

impl<E> From<std::io::Error> for ReadSignalsError<E> {
    fn from(value: std::io::Error) -> Self {
        Self::ReadError(value.into())
    }
}

pub type ReadSignalsResult<E> = Result<(), ReadSignalsError<E>>;

//////////////// Primitives

#[inline]
pub(crate) fn read_variant_u32(input: &mut impl Read) -> ReadResult<(u32, u32)> {
    let mut byte = [0u8; 1];
    let mut res = 0u32;
    // 32bit / 7bit = ~4.6
    for ii in 0..5u32 {
        input.read_exact(&mut byte)?;
        let [b] = byte;
        let value = (b as u32) & 0x7f;
        // Patched: the fifth byte's high bits fall off rather than overflow the shift.
        res |= value.checked_shl(7 * ii).unwrap_or(0);
        if (b & 0x80) == 0 {
            return Ok((res, ii + 1));
        }
    }
    Err(ReaderError::Leb128(32))
}

/// Fast-path LEB128 signed i64 decoder operating directly on a `&[u8]` slice.
/// Avoids `Read` trait dispatch and specialises the 1- and 2-byte cases which
/// cover the vast majority of FST chain entries (small delta offsets and aliases).
// Patched: reads past the end of the bytes are errors rather than index panics.
#[inline]
fn read_variant_i64(bytes: &mut &[u8]) -> ReadResult<i64> {
    let mut res = 0u64;
    for ii in 0..10u32 {
        let (&b, rest) = bytes.split_first().ok_or(ReaderError::Damaged(
            "a number runs past the end of its block",
        ))?;
        *bytes = rest;
        let shift_by = 7 * ii;
        res |= ((b & 0x7f) as u64) << shift_by;
        if b & 0x80 == 0 {
            if (b & 0x40) != 0 && (shift_by + 7) < u64::BITS {
                res |= u64::MAX << (shift_by + 7);
            }
            return Ok(res as i64);
        }
    }
    Err(ReaderError::Leb128(64))
}

#[inline]
pub(crate) fn read_variant_u64(input: &mut impl Read) -> ReadResult<(u64, usize)> {
    let mut byte = [0u8; 1];
    let mut res = 0u64;
    for ii in 0..10 {
        // 64bit / 7bit = ~9.1
        input.read_exact(&mut byte)?;
        let [b] = byte;
        let value = (b as u64) & 0x7f;
        res |= value.checked_shl(7 * ii as u32).unwrap_or(0);
        if (b & 0x80) == 0 {
            return Ok((res, ii + 1));
        }
    }
    Err(ReaderError::Leb128(64))
}

#[inline]
pub(crate) fn read_u64(input: &mut impl Read) -> ReadResult<u64> {
    let mut buf = [0u8; 8];
    input.read_exact(&mut buf)?;
    Ok(u64::from_be_bytes(buf))
}

#[inline]
pub(crate) fn read_u8(input: &mut impl Read) -> ReadResult<u8> {
    let mut buf = [0u8; 1];
    input.read_exact(&mut buf)?;
    let [byte] = buf;
    Ok(byte)
}

#[inline]
pub(crate) fn read_i8(input: &mut impl Read) -> ReadResult<i8> {
    let mut buf = [0u8; 1];
    input.read_exact(&mut buf)?;
    Ok(i8::from_be_bytes(buf))
}

pub(crate) fn read_c_str(input: &mut impl Read, max_len: usize) -> ReadResult<String> {
    let mut bytes: Vec<u8> = Vec::with_capacity(32);
    for _ in 0..max_len {
        let byte = read_u8(input)?;
        if byte == 0 {
            return Ok(String::from_utf8(bytes)?);
        } else {
            bytes.push(byte);
        }
    }
    Err(ReaderError::CStringTooLong(
        max_len,
        String::from_utf8_lossy(&bytes).to_string(),
    ))
}

#[inline] // inline to specialize on length
pub(crate) fn read_c_str_fixed_length(input: &mut impl Read, len: usize) -> ReadResult<String> {
    let mut bytes = read_bytes(input, len)?;
    let zero_index = bytes
        .iter()
        .position(|b| *b == 0u8)
        .unwrap_or(len.saturating_sub(1));
    let str_len = zero_index;
    bytes.truncate(str_len);
    Ok(String::from_utf8(bytes)?)
}

const RCV_STR: [u8; 8] = *b"xzhuwl-?";
#[inline]
pub(crate) fn one_bit_signal_value_to_char(vli: u32) -> u8 {
    if (vli & 1) == 0 {
        (((vli >> 1) & 1) as u8) | b'0'
    } else {
        RCV_STR
            .get(((vli >> 1) & 7) as usize)
            .copied()
            .unwrap_or(b'x')
    }
}

/// Decodes a digital (1/0) signal. This is indicated by bit0 in vli being cleared.
#[inline]
pub(crate) fn multi_bit_digital_signal_to_chars(bytes: &[u8], len: usize, output: &mut Vec<u8>) {
    output.resize(len, 0);
    for (ii, out) in output.iter_mut().enumerate() {
        let byte_id = ii / 8;
        let bit_id = 7 - (ii & 7);
        let bit = (bytes.get(byte_id).copied().unwrap_or(0) >> bit_id) & 1;
        *out = bit | b'0';
    }
}

fn tail(bytes: &[u8], offset: u32) -> ReadResult<&[u8]> {
    bytes
        .get(offset as usize..)
        .ok_or(ReaderError::Damaged("a value change points past its block"))
}

pub(crate) fn read_one_bit_signal_time_delta(bytes: &[u8], offset: u32) -> ReadResult<usize> {
    let mut slice = tail(bytes, offset)?;
    let (vli, _) = read_variant_u32(&mut slice)?;
    let shift_count = 2u32 << (vli & 1);
    Ok((vli >> shift_count) as usize)
}

pub(crate) fn read_multi_bit_signal_time_delta(bytes: &[u8], offset: u32) -> ReadResult<usize> {
    let mut slice = tail(bytes, offset)?;
    let (vli, _) = read_variant_u32(&mut slice)?;
    Ok((vli >> 1) as usize)
}

/// Reads ZLib compressed bytes.
pub(crate) fn read_zlib_compressed_bytes(
    input: &mut (impl Read + Seek),
    uncompressed_length: u64,
    compressed_length: u64,
    allow_uncompressed: bool,
) -> ReadResult<Vec<u8>> {
    // Patched: both lengths are checked before anything is read, and a block that unpacks to
    // another length is an error rather than an assertion.
    let compressed_len = checked_len(compressed_length)?;
    let bytes = if uncompressed_length == compressed_length && allow_uncompressed {
        read_bytes(input, compressed_len)?
    } else {
        let uncompressed_len = unpacked_len(uncompressed_length, compressed_length)?;
        let compressed = read_bytes(input, compressed_len)?;
        miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(
            compressed.as_slice(),
            uncompressed_len,
        )?
    };
    if bytes.len() as u64 != uncompressed_length {
        return Err(ReaderError::Damaged(
            "a zlib block unpacks to the wrong length",
        ));
    }
    Ok(bytes)
}

// Patched: no memory is set aside up front for a length read from the file (the buffer grows
// only as bytes arrive), the length is capped, and a file that ends early is an error rather than
// a short read.
#[inline]
pub(crate) fn read_bytes(input: &mut impl Read, len: usize) -> ReadResult<Vec<u8>> {
    if len > MAX_UNPACKED {
        return Err(ReaderError::Limit("an FST block is too large"));
    }
    let mut buf: Vec<u8> = Vec::new();
    input.take(len as u64).read_to_end(&mut buf)?;
    if buf.len() != len {
        return Err(ReaderError::Io(std::io::ErrorKind::UnexpectedEof.into()));
    }
    Ok(buf)
}

pub(crate) fn read_block_tpe(input: &mut impl Read) -> ReadResult<BlockType> {
    Ok(BlockType::try_from(read_u8(input)?)?)
}

pub(crate) fn determine_f64_endian(
    input: &mut impl Read,
    needle: f64,
) -> ReadResult<FloatingPointEndian> {
    let bytes = read_bytes(input, 8)?;
    let mut byte_reader: &[u8] = &bytes;
    let le = read_f64(&mut byte_reader, FloatingPointEndian::Little)?;
    if le == needle {
        return Ok(FloatingPointEndian::Little);
    }
    byte_reader = &bytes;
    let be = read_f64(&mut byte_reader, FloatingPointEndian::Big)?;
    if be == needle {
        Ok(FloatingPointEndian::Big)
    } else {
        Err(ReaderError::Damaged(
            "the header's floating-point check value is wrong",
        ))
    }
}

#[inline]
pub(crate) fn read_f64(input: &mut impl Read, endian: FloatingPointEndian) -> ReadResult<f64> {
    let mut buf = [0u8; 8];
    input.read_exact(&mut buf)?;
    match endian {
        FloatingPointEndian::Little => Ok(f64::from_le_bytes(buf)),
        FloatingPointEndian::Big => Ok(f64::from_be_bytes(buf)),
    }
}

fn read_lz4_compressed_bytes(
    input: &mut impl Read,
    uncompressed_length: usize,
    compressed_length: usize,
) -> ReadResult<Vec<u8>> {
    // Patched: lz4_flex sets aside the unpacked length up front, so it is checked first.
    let uncompressed_length = unpacked_len(uncompressed_length as u64, compressed_length as u64)?;
    let compressed = read_bytes(input, compressed_length)?;
    let bytes = lz4_flex::decompress(&compressed, uncompressed_length)?;
    Ok(bytes)
}

//////////////// Header

const HEADER_LENGTH: u64 = 329;
const HEADER_VERSION_MAX_LEN: usize = 128;
const HEADER_DATE_MAX_LEN: usize = 119;
pub(crate) fn read_header(input: &mut impl Read) -> ReadResult<(Header, FloatingPointEndian)> {
    let section_length = read_u64(input)?;
    if section_length != HEADER_LENGTH {
        return Err(ReaderError::Damaged(
            "the header block has the wrong length",
        ));
    }
    let start_time = read_u64(input)?;
    let end_time = read_u64(input)?;
    let float_endian = determine_f64_endian(input, DOUBLE_ENDIAN_TEST)?;
    let memory_used_by_writer = read_u64(input)?;
    let scope_count = read_u64(input)?;
    let var_count = read_u64(input)?;
    let max_var_id_code = read_u64(input)?;
    let vc_section_count = read_u64(input)?;
    let timescale_exponent = read_i8(input)?;
    let version = read_c_str_fixed_length(input, HEADER_VERSION_MAX_LEN)?;
    // this size was reduced compared to what is documented in block_format.txt
    let date = read_c_str_fixed_length(input, HEADER_DATE_MAX_LEN)?;
    let file_type = FileType::try_from(read_u8(input)?)?;
    let time_zero = read_u64(input)?;

    let header = Header {
        start_time,
        end_time,
        memory_used_by_writer,
        scope_count,
        var_count,
        max_var_id_code,
        vc_section_count,
        timescale_exponent,
        version,
        date,
        file_type,
        time_zero,
    };
    Ok((header, float_endian))
}

//////////////// Geometry

pub(crate) fn read_geometry(input: &mut (impl Read + Seek)) -> ReadResult<Vec<SignalInfo>> {
    let section_length = read_u64(input)?;
    let uncompressed_length = read_u64(input)?;
    let max_handle = read_u64(input)?;
    let compressed_length = sub(section_length, 3 * 8)?;
    if max_handle > MAX_SIGNALS {
        return Err(ReaderError::Limit("variable count"));
    }

    let bytes = read_zlib_compressed_bytes(input, uncompressed_length, compressed_length, true)?;

    let mut signals: Vec<SignalInfo> = Vec::with_capacity(max_handle as usize);
    let mut byte_reader: &[u8] = &bytes;

    for _ii in 0..max_handle {
        let (value, _) = read_variant_u32(&mut byte_reader)?;
        let info = SignalInfo::from_file_format(value);
        // Patched: a signal wider than the widest FerroSignal keeps is refused here, before a
        // value of that width is unpacked.
        if info.len() as u64 > MAX_SIGNAL_BITS {
            return Err(ReaderError::Limit("variable width"));
        }
        signals.push(info);
    }
    Ok(signals)
}

//////////////// Blackout

pub(crate) fn read_blackout(input: &mut (impl Read + Seek)) -> ReadResult<Vec<BlackoutData>> {
    // remember start for later sanity check
    let start = input.stream_position()?;
    let section_length = read_u64(input)?;
    let (num_blackouts, _) = read_variant_u32(input)?;
    // Patched: no memory set aside from the file's count, wrapping time, and a length mismatch
    // is an error rather than an assertion.
    let mut blackouts = Vec::new();
    let mut current_blackout = 0u64;
    for _ in 0..num_blackouts {
        let activity = read_u8(input)? != 0;
        let (delta, _) = read_variant_u64(input)?;
        current_blackout = current_blackout.wrapping_add(delta);
        let bo = BlackoutData {
            time: current_blackout,
            contains_activity: activity,
        };
        blackouts.push(bo);
    }
    let end = input.stream_position()?;
    if start.checked_add(section_length) != Some(end) {
        return Err(ReaderError::Damaged(
            "the blackout block has the wrong length",
        ));
    }
    Ok(blackouts)
}

//////////////// Hierarchy

/// uncompresses zlib compressed bytes with a gzip header
fn read_gzip_compressed_bytes(
    input: &mut impl Read,
    uncompressed_len: usize,
    compressed_len: usize,
) -> ReadResult<Vec<u8>> {
    read_gzip_header(input)?;
    // we do not care about other header bytes
    let data_len = compressed_len
        .checked_sub(10)
        .ok_or(ReaderError::Damaged("a gzip block is too short"))?;
    let uncompressed_len = unpacked_len(uncompressed_len as u64, data_len as u64)?;
    let data = read_bytes(input, data_len)?;
    let uncompressed =
        miniz_oxide::inflate::decompress_to_vec_with_limit(data.as_slice(), uncompressed_len)?;
    Ok(uncompressed)
}

pub(crate) fn read_gzip_header(input: &mut impl Read) -> ReadResult<()> {
    let mut header = [0u8; 10];
    input.read_exact(&mut header)?;
    let [magic0, magic1, method, flag, ..] = header;
    let correct_magic = magic0 == 0x1f && magic1 == 0x8b;
    if !correct_magic {
        return Err(ReaderError::GZipHeader(format!(
            "expected magic bytes (0x1f, 0x8b) got {header:x?}"
        )));
    }
    let is_deflate_compressed = method == 8;
    if !is_deflate_compressed {
        return Err(ReaderError::GZipHeader(format!(
            "expected deflate compression (8) got {method:x?}"
        )));
    }
    if flag != 0 {
        return Err(ReaderError::GZipHeader(format!(
            "TODO currently extra flags are not supported {flag}"
        )));
    }
    Ok(())
}

// Patched: the uncompressed form (only used to rebuild incomplete files) is left out, lengths
// are checked, and a wrong unpacked length is an error rather than an assertion.
pub(crate) fn read_hierarchy_bytes(
    input: &mut (impl Read + Seek),
    compression: HierarchyCompression,
) -> ReadResult<Vec<u8>> {
    let section_length = read_u64(input)?;
    let uncompressed_length = checked_len(read_u64(input)?)?;
    let compressed_length = checked_len(sub(section_length, 2 * 8)?)?;
    let bytes = match compression {
        HierarchyCompression::ZLib => {
            read_gzip_compressed_bytes(input, uncompressed_length, compressed_length)?
        }
        HierarchyCompression::Lz4 => {
            read_lz4_compressed_bytes(input, uncompressed_length, compressed_length)?
        }
        HierarchyCompression::Lz4Duo => {
            // the length after the _first_ decompression
            let (len, skiplen) = read_variant_u64(input)?;
            let lvl1_len = checked_len(len)?;
            let lvl1_compressed = compressed_length
                .checked_sub(skiplen)
                .ok_or(ReaderError::Damaged("a hierarchy block is too short"))?;
            let lvl1 = read_lz4_compressed_bytes(input, lvl1_len, lvl1_compressed)?;
            let mut lvl1_reader = lvl1.as_slice();
            read_lz4_compressed_bytes(&mut lvl1_reader, uncompressed_length, lvl1_len)?
        }
    };
    if bytes.len() != uncompressed_length {
        return Err(ReaderError::Damaged(
            "the hierarchy unpacks to the wrong length",
        ));
    }
    Ok(bytes)
}

fn enum_table_from_string(value: String, handle: u64) -> ReadResult<FstHierarchyEntry> {
    let parts: Vec<&str> = value.split(' ').collect();
    if parts.len() < 2 {
        return Err(ReaderError::EnumTableString(
            "not enough spaces".to_string(),
            value,
        ));
    }
    // Patched: counts from the string are checked and every part is read with `get`.
    let (Some(name), Some(count)) = (parts.first(), parts.get(1)) else {
        return Err(ReaderError::EnumTableString(
            "not enough spaces".to_string(),
            value,
        ));
    };
    let name = name.to_string();
    let element_count = count.parse::<usize>()?;
    let expected_part_len = element_count.saturating_mul(2);
    if parts.len() - 2 != expected_part_len {
        return Err(ReaderError::EnumTableString(
            format!(
                "expected {} parts got {}",
                expected_part_len,
                parts.len() - 2
            ),
            value,
        ));
    }
    let mut mapping = Vec::with_capacity(element_count);
    let names = parts.get(2..2 + element_count).unwrap_or_default();
    let values = parts.get(2 + element_count..).unwrap_or_default();
    for (name, value) in names.iter().zip(values) {
        mapping.push((value.to_string(), name.to_string()));
    }
    // TODO: deal with correct de-escaping
    Ok(FstHierarchyEntry::EnumTable {
        name,
        handle,
        mapping,
    })
}

const FST_SUP_VAR_DATA_TYPE_BITS: u32 = 10;
const FST_SUP_VAR_DATA_TYPE_MASK: u64 = (1 << FST_SUP_VAR_DATA_TYPE_BITS) - 1;

fn parse_misc_attribute(
    name: String,
    tpe: MiscType,
    arg: u64,
    arg2: Option<u64>,
) -> ReadResult<FstHierarchyEntry> {
    let res = match tpe {
        MiscType::Comment => FstHierarchyEntry::Comment { string: name },
        // Patched: attributes the original left unhandled (with a panic) carry nothing this
        // reader draws, so they are passed on as comments.
        MiscType::EnvVar | MiscType::ValueList | MiscType::Unknown => {
            FstHierarchyEntry::Comment { string: name }
        }
        MiscType::SupVar => {
            // This attribute supplies VHDL specific information and is used by GHDL
            let var_type = (arg >> FST_SUP_VAR_DATA_TYPE_BITS) as u8;
            let data_type = (arg & FST_SUP_VAR_DATA_TYPE_MASK) as u8;
            FstHierarchyEntry::VhdlVarInfo {
                type_name: name,
                var_type: FstVhdlVarType::try_from_primitive(var_type)?,
                data_type: FstVhdlDataType::try_from_primitive(data_type)?,
            }
        }
        MiscType::PathName => FstHierarchyEntry::PathName { name, id: arg },
        MiscType::SourceStem => FstHierarchyEntry::SourceStem {
            is_instantiation: false,
            path_id: arg2.ok_or(ReaderError::Damaged("a source attribute has no path"))?,
            line: arg,
        },
        MiscType::SourceInstantiationStem => FstHierarchyEntry::SourceStem {
            is_instantiation: true,
            path_id: arg2.ok_or(ReaderError::Damaged("a source attribute has no path"))?,
            line: arg,
        },
        MiscType::EnumTable => {
            if name.is_empty() {
                FstHierarchyEntry::EnumTableRef { handle: arg }
            } else {
                enum_table_from_string(name, arg)?
            }
        }
    };
    Ok(res)
}

fn read_hierarchy_attribute_arg2_encoded_as_name(input: &mut impl Read) -> ReadResult<u64> {
    let (value, _) = read_variant_u64(input)?;
    let end_byte = read_u8(input)?;
    if end_byte != 0 {
        return Err(ReaderError::Damaged("an attribute is not zero terminated"));
    }
    Ok(value)
}

const HIERARCHY_TPE_VCD_SCOPE: u8 = 254;
const HIERARCHY_TPE_VCD_UP_SCOPE: u8 = 255;
const HIERARCHY_TPE_VCD_ATTRIBUTE_BEGIN: u8 = 252;
const HIERARCHY_TPE_VCD_ATTRIBUTE_END: u8 = 253;

pub(crate) fn read_hierarchy_entry(
    input: &mut impl Read,
    handle_count: &mut u32,
) -> ReadResult<Option<FstHierarchyEntry>> {
    let entry_tpe = match read_u8(input) {
        Ok(tpe) => tpe,
        Err(_) => return Ok(None),
    };
    let entry = match entry_tpe {
        HIERARCHY_TPE_VCD_SCOPE => {
            // VcdScope (ScopeType)
            let tpe = FstScopeType::try_from_primitive(read_u8(input)?)?;
            let name = read_c_str(input, HIERARCHY_NAME_MAX_SIZE)?;
            let component = read_c_str(input, HIERARCHY_NAME_MAX_SIZE)?;
            FstHierarchyEntry::Scope {
                tpe,
                name,
                component,
            }
        }
        0..=29 => {
            // VcdEvent ... SvShortReal (VariableType)
            let tpe = FstVarType::try_from_primitive(entry_tpe)?;
            let direction = FstVarDirection::try_from_primitive(read_u8(input)?)?;
            let name = read_c_str(input, HIERARCHY_NAME_MAX_SIZE)?;
            let (raw_length, _) = read_variant_u32(input)?;
            let length = if tpe == FstVarType::Port {
                // remove delimiting spaces and adjust signal size
                raw_length.saturating_sub(2) / 3
            } else {
                raw_length
            };
            let (alias, _) = read_variant_u32(input)?;
            let bad_handle = ReaderError::Damaged("a variable handle is out of range");
            let (is_alias, handle) = if alias == 0 {
                *handle_count = handle_count.checked_add(1).ok_or(bad_handle)?;
                (false, FstSignalHandle::new(*handle_count))
            } else {
                (true, FstSignalHandle::new(alias))
            };
            let handle = handle.ok_or(ReaderError::Damaged("a variable handle is zero"))?;
            FstHierarchyEntry::Var {
                tpe,
                direction,
                name,
                length,
                handle,
                is_alias,
            }
        }
        HIERARCHY_TPE_VCD_UP_SCOPE => {
            // VcdUpScope (ScopeType)
            FstHierarchyEntry::UpScope
        }
        HIERARCHY_TPE_VCD_ATTRIBUTE_BEGIN => {
            let tpe = AttributeType::try_from_primitive(read_u8(input)?)?;
            match tpe {
                AttributeType::Misc => {
                    let subtype = MiscType::try_from_primitive(read_u8(input)?)?;
                    let (name, arg2) = match subtype {
                        MiscType::SourceStem | MiscType::SourceInstantiationStem => {
                            let arg2 = read_hierarchy_attribute_arg2_encoded_as_name(input)?;
                            ("".to_string(), Some(arg2))
                        }
                        _ => {
                            let name = read_c_str(input, HIERARCHY_ATTRIBUTE_MAX_SIZE)?;
                            (name, None)
                        }
                    };
                    let (arg, _) = read_variant_u64(input)?;
                    parse_misc_attribute(name, subtype, arg, arg2)?
                }
                AttributeType::Array => {
                    let array_type = FstArrayType::try_from_primitive(read_u8(input)?)?;
                    let name = read_c_str(input, HIERARCHY_NAME_MAX_SIZE)?;
                    let (left_right, _) = read_variant_u64(input)?;
                    let mask32 = u32::MAX as u64;
                    let left = ((left_right >> 32) & mask32) as i32;
                    let right = (left_right & mask32) as i32;
                    FstHierarchyEntry::Array {
                        name,
                        array_type,
                        left,
                        right,
                    }
                }
                AttributeType::Enum => {
                    let enum_type = FstEnumType::try_from_primitive(read_u8(input)?)?;
                    let name = read_c_str(input, HIERARCHY_NAME_MAX_SIZE)?;
                    let (value, _) = read_variant_u64(input)?;

                    FstHierarchyEntry::SVEnum {
                        name,
                        enum_type,
                        value,
                    }
                }
                AttributeType::Pack => {
                    let pack_type = FstPackType::try_from_primitive(read_u8(input)?)?;
                    let name = read_c_str(input, HIERARCHY_NAME_MAX_SIZE)?;
                    let (value, _) = read_variant_u64(input)?;

                    FstHierarchyEntry::Pack {
                        name,
                        pack_type,
                        value,
                    }
                }
            }
        }
        HIERARCHY_TPE_VCD_ATTRIBUTE_END => {
            // GenAttributeEnd (ScopeType)
            FstHierarchyEntry::AttributeEnd
        }

        _ => {
            return Err(ReaderError::Damaged(
                "the hierarchy has an entry of unknown type",
            ));
        }
    };

    Ok(Some(entry))
}

//////////////// Vale Change Data

pub(crate) fn read_packed_signal_value_bytes(
    input: &mut (impl Read + Seek),
    len: u32,
    tpe: ValueChangePackType,
) -> ReadResult<Vec<u8>> {
    let (value, skiplen) = read_variant_u32(input)?;
    // Patched: the length left after the count is checked.
    let rest = len
        .checked_sub(skiplen)
        .ok_or(ReaderError::Damaged("a value change block is too short"))?;
    if value != 0 {
        let uncompressed_length = value as u64;
        let uncompressed: Vec<u8> = match tpe {
            ValueChangePackType::Lz4 => {
                let compressed_length = rest as u64;
                read_lz4_compressed_bytes(
                    input,
                    uncompressed_length as usize,
                    compressed_length as usize,
                )?
            }
            ValueChangePackType::FastLz => {
                let compressed_length = rest as u64;
                super::fastlz::decompress(
                    input,
                    compressed_length as usize,
                    unpacked_len(uncompressed_length, compressed_length)?,
                )?
            }
            ValueChangePackType::Zlib => {
                let compressed_length = len as u64;
                // Important: for signals, we do not skip decompression,
                // even if the compressed and uncompressed length are the same
                read_zlib_compressed_bytes(input, uncompressed_length, compressed_length, false)?
            }
        };
        Ok(uncompressed)
    } else {
        let bytes = read_bytes(input, rest as usize)?;
        Ok(bytes)
    }
}

// Patched: offsets and lengths are checked, the item count may not exceed the bytes that hold
// the items (each takes at least one), and time that overflows is an error.
pub(crate) fn read_time_table(
    input: &mut (impl Read + Seek),
    section_start: u64,
    section_length: u64,
) -> ReadResult<(u64, Vec<u64>)> {
    // the time block meta data is in the last 24 bytes at the end of the section
    let meta_start = sub(add(section_start, section_length)?, 3 * 8)?;
    input.seek(SeekFrom::Start(meta_start))?;
    let uncompressed_length = read_u64(input)?;
    let compressed_length = read_u64(input)?;
    let number_of_items = read_u64(input)?;
    if compressed_length > section_length {
        return Err(ReaderError::Damaged(
            "the time table is longer than its section",
        ));
    }

    // now that we know how long the block actually is, we can go back to it
    input.seek(SeekFrom::Start(sub(meta_start, compressed_length)?))?;
    let bytes = read_zlib_compressed_bytes(input, uncompressed_length, compressed_length, true)?;
    if number_of_items > bytes.len() as u64 {
        return Err(ReaderError::Damaged(
            "the time table has more items than bytes",
        ));
    }
    let mut byte_reader: &[u8] = &bytes;
    let mut time_table: Vec<u64> = Vec::with_capacity(number_of_items as usize);
    let mut time_val: u64 = 0; // running time counter

    for _ in 0..number_of_items {
        let (value, _) = read_variant_u64(&mut byte_reader)?;
        time_val = add(time_val, value)?;
        time_table.push(time_val);
    }

    let time_section_length = add(compressed_length, 3 * 8)?;
    Ok((time_section_length, time_table))
}

#[allow(clippy::too_many_arguments)]
#[inline]
pub(crate) fn read_frame<E>(
    input: &mut (impl Read + Seek),
    section_start: u64,
    section_length: u64,
    signals: &[SignalInfo],
    signal_filter: &BitMask,
    float_endian: FloatingPointEndian,
    start_time: u64,
    callback: &mut impl FnMut(u64, FstSignalHandle, FstSignalValue) -> std::result::Result<(), E>,
) -> ReadSignalsResult<E> {
    // we skip the section header (section_length, start_time, end_time, ???)
    // Patched: the assertions on lengths and the signal count are errors.
    input.seek(SeekFrom::Start(add(section_start, 4 * 8)?))?;
    let (uncompressed_length, _) = read_variant_u64(input)?;
    let (compressed_length, _) = read_variant_u64(input)?;
    let (max_handle, _) = read_variant_u64(input)?;
    if compressed_length > section_length {
        return Err(ReaderError::Damaged("the first frame is longer than its section").into());
    }
    let bytes_vec =
        read_zlib_compressed_bytes(input, uncompressed_length, compressed_length, true)?;
    let mut bytes = std::io::Cursor::new(bytes_vec);

    if signals.len() as u64 != max_handle {
        return Err(ReaderError::Damaged("the first frame has the wrong signal count").into());
    }
    for (idx, signal) in signals.iter().enumerate() {
        let signal_length = signal.len();
        if signal_filter.is_set(idx) {
            let handle = FstSignalHandle::from_index(idx)
                .ok_or(ReaderError::Damaged("a signal index is out of range"))?;
            match signal_length {
                0 => {} // ignore since variable-length records have no initial value
                len => {
                    if !signal.is_real() {
                        let value = read_bytes(&mut bytes, len as usize)?;
                        callback(start_time, handle, FstSignalValue::String(&value))
                            .map_err(ReadSignalsError::CallbackError)?;
                    } else {
                        let value = read_f64(&mut bytes, float_endian)?;
                        callback(start_time, handle, FstSignalValue::Real(value))
                            .map_err(ReadSignalsError::CallbackError)?;
                    }
                }
            }
        } else {
            // skip
            bytes.seek(SeekFrom::Current(signal_length as i64))?;
        }
    }
    Ok(())
}

#[inline]
pub(crate) fn skip_frame(input: &mut (impl Read + Seek), section_start: u64) -> ReadResult<()> {
    // we skip the section header (section_length, start_time, end_time, ???)
    input.seek(SeekFrom::Start(add(section_start, 4 * 8)?))?;
    let (_uncompressed_length, _) = read_variant_u64(input)?;
    let (compressed_length, _) = read_variant_u64(input)?;
    let (_max_handle, _) = read_variant_u64(input)?;
    let skip = i64::try_from(compressed_length)
        .map_err(|_| ReaderError::Damaged("the first frame is too long"))?;
    input.seek(SeekFrom::Current(skip))?;
    Ok(())
}

/// Table of signal offsets inside a data block.
#[derive(Debug)]
pub(crate) struct OffsetTable(Vec<SignalDataLoc>);

impl From<Vec<SignalDataLoc>> for OffsetTable {
    fn from(value: Vec<SignalDataLoc>) -> Self {
        Self(value)
    }
}

impl OffsetTable {
    // Patched: an alias that points at another alias or at nothing is an error rather than a
    // panic, and every lookup uses `get`.
    pub(crate) fn get_entry(&self, signal_idx: usize) -> ReadResult<Option<OffsetEntry>> {
        let entry = |offset: &NonZeroU32, len: &NonZeroU32| OffsetEntry {
            signal_idx,
            offset: offset.get() as u64,
            len: len.get(),
        };
        match self.0.get(signal_idx) {
            None | Some(SignalDataLoc::None) => Ok(None),
            // aliases should always directly point to an offset,
            // so we should not have to recurse!
            Some(SignalDataLoc::Alias(alias_idx)) => match self.0.get(*alias_idx as usize) {
                Some(SignalDataLoc::Offset(offset, len)) => Ok(Some(entry(offset, len))),
                _ => Err(ReaderError::Damaged("a signal alias points at no data")),
            },
            Some(SignalDataLoc::Offset(offset, len)) => Ok(Some(entry(offset, len))),
        }
    }
}

#[derive(Debug)]
pub(crate) struct OffsetEntry {
    pub(crate) signal_idx: usize,
    pub(crate) offset: u64,
    pub(crate) len: u32,
}

// Patched (both chain readers below): the table may not grow past `max_handle` entries, which
// the caller has checked against the signal count; offsets must grow and stay in range; and
// every write uses `get_mut`. The original panicked on all three.
fn bad_chain() -> ReaderError {
    ReaderError::Damaged("the value change chain is damaged")
}

/// The data location from `prev` to `next`: `next` must lie past `prev`.
fn offset_span(prev: NonZeroU32, next: u32) -> ReadResult<SignalDataLoc> {
    let len = next
        .checked_sub(prev.get())
        .and_then(NonZeroU32::new)
        .ok_or_else(bad_chain)?;
    Ok(SignalDataLoc::Offset(prev, len))
}

fn read_value_change_alias2(
    mut chain_bytes: &[u8],
    max_handle: u64,
    last_table_entry: u32,
) -> ReadResult<OffsetTable> {
    let mut table = vec![SignalDataLoc::None; max_handle as usize];
    let mut idx = 0_usize;
    let mut offset: Option<NonZeroU32> = None;
    let mut prev_alias = 0u32;
    let mut prev_offset_idx = 0usize;
    while let Some(&kind) = chain_bytes.first() {
        if (kind & 1) == 1 {
            let shval = read_variant_i64(&mut chain_bytes)? >> 1;
            match shval.cmp(&0) {
                Ordering::Greater => {
                    // a new incremental offset
                    let base = offset.map(|o| o.get()).unwrap_or_default() as i64;
                    let new_offset = base
                        .checked_add(shval)
                        .and_then(|v| u32::try_from(v).ok())
                        .and_then(NonZeroU32::new)
                        .ok_or_else(bad_chain)?;
                    // if there was a previous entry, we need to update the length
                    if let Some(prev_offset) = offset {
                        *table.get_mut(prev_offset_idx).ok_or_else(bad_chain)? =
                            offset_span(prev_offset, new_offset.get())?;
                    }
                    if table.get(idx).is_none() {
                        return Err(bad_chain());
                    }
                    offset = Some(new_offset);
                    prev_offset_idx = idx;
                    // increase index, value will be replaced as soon as we know the length
                    idx += 1;
                }
                Ordering::Less => {
                    // new signal alias
                    prev_alias = u32::try_from(shval.saturating_neg().saturating_sub(1))
                        .map_err(|_| bad_chain())?;
                    *table.get_mut(idx).ok_or_else(bad_chain)? = SignalDataLoc::Alias(prev_alias);
                    idx += 1;
                }
                Ordering::Equal => {
                    // same signal alias as previous signal
                    *table.get_mut(idx).ok_or_else(bad_chain)? = SignalDataLoc::Alias(prev_alias);
                    idx += 1;
                }
            }
        } else {
            // a block of signals that do not have any data
            let (value, _) = read_variant_u32(&mut chain_bytes)?;
            let zeros = value >> 1;
            idx = idx.saturating_add(zeros as usize);
        }
    }

    // if there was a previous entry, we need to update the length
    if let Some(prev_offset) = offset {
        *table.get_mut(prev_offset_idx).ok_or_else(bad_chain)? =
            offset_span(prev_offset, last_table_entry)?;
    }

    Ok(table.into())
}

fn read_value_change_alias(
    mut chain_bytes: &[u8],
    max_handle: u64,
    last_table_entry: u32,
) -> ReadResult<OffsetTable> {
    let max_len = max_handle as usize;
    let mut table = Vec::with_capacity(max_len);
    let mut prev_offset_idx = 0usize;
    let mut offset: Option<NonZeroU32> = None;
    while !chain_bytes.is_empty() {
        let (raw_val, _) = read_variant_u32(&mut chain_bytes)?;
        let idx = table.len();
        let added = if raw_val == 0 || (raw_val & 1) == 1 {
            1
        } else {
            (raw_val >> 1) as usize
        };
        if idx.saturating_add(added) > max_len {
            return Err(bad_chain());
        }
        if raw_val == 0 {
            let (raw_alias, _) = read_variant_u32(&mut chain_bytes)?;
            let alias = raw_alias.checked_sub(1).ok_or_else(bad_chain)?;
            table.push(SignalDataLoc::Alias(alias));
        } else if (raw_val & 1) == 1 {
            // a new incremental offset
            let new_offset = offset
                .map(|o| o.get())
                .unwrap_or_default()
                .checked_add(raw_val >> 1)
                .and_then(NonZeroU32::new)
                .ok_or_else(bad_chain)?;
            // if there was a previous entry, we need to update the length
            if let Some(prev_offset) = offset {
                *table.get_mut(prev_offset_idx).ok_or_else(bad_chain)? =
                    offset_span(prev_offset, new_offset.get())?;
            }
            offset = Some(new_offset);
            prev_offset_idx = idx;
            // push a placeholder which will be replaced as soon as we know the length
            table.push(SignalDataLoc::None);
        } else {
            // a block of signals that do not have any data
            table.resize(idx + added, SignalDataLoc::None);
        }
    }

    // if there was a previous entry, we need to update the length
    if let Some(prev_offset) = offset {
        *table.get_mut(prev_offset_idx).ok_or_else(bad_chain)? =
            offset_span(prev_offset, last_table_entry)?;
    }

    Ok(table.into())
}

/// Indicates the location of the signal data for the current block.
#[derive(Debug, Copy, Clone)]
pub(crate) enum SignalDataLoc {
    /// The signal has no value changes in the current block.
    None,
    /// The signal has the same offset as another signal.
    Alias(u32),
    /// The signal has a new offset.
    Offset(NonZeroU32, NonZeroU32),
}

pub(crate) fn read_signal_locs(
    input: &mut (impl Read + Seek),
    chain_len_offset: u64,
    section_kind: DataSectionKind,
    max_handle: u64,
    start: u64,
) -> ReadResult<OffsetTable> {
    input.seek(SeekFrom::Start(chain_len_offset))?;
    let chain_compressed_length = read_u64(input)?;

    // Patched: the chain's place and length are checked.
    // the chain starts _chain_length_ bytes before the chain length
    let chain_start = sub(chain_len_offset, chain_compressed_length)?;
    input.seek(SeekFrom::Start(chain_start))?;
    let chain_bytes = read_bytes(input, checked_len(chain_compressed_length)?)?;

    let last_table_entry = u32::try_from(sub(chain_start, start)?)
        .map_err(|_| ReaderError::Damaged("the value change chain is too far away"))?; // indx_pos - vc_start
    if section_kind == DataSectionKind::DynamicAlias2 {
        read_value_change_alias2(&chain_bytes, max_handle, last_table_entry)
    } else {
        read_value_change_alias(&chain_bytes, max_handle, last_table_entry)
    }
}
