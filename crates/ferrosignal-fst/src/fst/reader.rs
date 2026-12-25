// SPDX-License-Identifier: GPL-3.0-or-later
// Patched copy of fst-reader 0.17.1; the original notice follows.
// Copyright 2023 The Regents of the University of California
// Copyright 2024 Cornell University
// released under BSD 3-Clause License
// author: Kevin Laeufer <laeufer@cornell.edu>

use super::io::*;
use super::types::*;
use std::io::{BufRead, Read, Seek, SeekFrom, Write};

// Patched: reading incomplete files with a separate hierarchy file, the time table, the quick
// file check and the signal and time filters are left out (FerroSignal reads whole, finished
// files). Every panic, assertion and unchecked length below is an error instead; each change
// carries a "Patched" note.

/// Reads in a FST file.
pub struct FstReader<R: BufRead + Seek> {
    input: InputVariant<R>,
    meta: MetaData,
}

enum InputVariant<R: BufRead + Seek> {
    Original(R),
    UncompressedInMem(std::io::Cursor<Vec<u8>>),
}

/// Filter the changes by time.
///
/// The time filter is inclusive, i.e. it includes all changes in `start..=end`.
pub struct FstFilter {
    pub start: u64,
    pub end: Option<u64>,
}

impl FstFilter {
    pub fn all() -> Self {
        FstFilter {
            start: 0,
            end: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FstHeader {
    /// time of first sample
    pub start_time: u64,
    /// time of last sample
    pub end_time: u64,
    /// number of variables in the design
    pub var_count: u64,
    /// the highest signal handle; indicates the number of unique signals
    pub max_handle: u64,
    /// human readable version string
    pub version: String,
    /// human readable times stamp
    pub date: String,
    /// the exponent of the timescale; timescale will be 10^(exponent) seconds
    pub timescale_exponent: i8,
}

impl<R: BufRead + Seek> FstReader<R> {
    /// Reads in the FST file meta-data.
    pub fn open(mut input: R) -> Result<Self> {
        let uncompressed_input = uncompress_gzip_wrapper(&mut input)?;
        match uncompressed_input {
            UncompressGzipWrapper::None => {
                let mut header_reader = HeaderReader::new(input);
                header_reader.read()?;
                let (input, meta) = header_reader.into_input_and_meta_data()?;
                Ok(FstReader {
                    input: InputVariant::Original(input),
                    meta,
                })
            }
            UncompressGzipWrapper::InMemory(uc) => {
                let mut header_reader = HeaderReader::new(uc);
                header_reader.read()?;
                let (uc2, meta) = header_reader.into_input_and_meta_data()?;
                Ok(FstReader {
                    input: InputVariant::UncompressedInMem(uc2),
                    meta,
                })
            }
        }
    }

    pub fn get_header(&self) -> FstHeader {
        FstHeader {
            start_time: self.meta.header.start_time,
            end_time: self.meta.header.end_time,
            var_count: self.meta.header.var_count,
            max_handle: self.meta.header.max_var_id_code,
            version: self.meta.header.version.clone(),
            date: self.meta.header.date.clone(),
            timescale_exponent: self.meta.header.timescale_exponent,
        }
    }

    /// Reads the hierarchy and calls callback for every item.
    pub fn read_hierarchy(&mut self, callback: impl FnMut(FstHierarchyEntry)) -> Result<()> {
        match &mut self.input {
            InputVariant::Original(input) => read_hierarchy(input, &self.meta, callback),
            InputVariant::UncompressedInMem(input) => read_hierarchy(input, &self.meta, callback),
        }
    }

    /// Read signal values for a specific time interval.
    pub fn read_signals<E>(
        &mut self,
        filter: &FstFilter,
        callback: impl FnMut(u64, FstSignalHandle, FstSignalValue) -> std::result::Result<(), E>,
    ) -> ReadSignalsResult<E> {
        let signal_count = self.meta.signals.len();
        let data_filter = DataFilter {
            start: filter.start,
            end: filter.end.unwrap_or(self.meta.header.end_time),
            signals: BitMask::repeat(true, signal_count),
        };

        // build and run reader
        match &mut self.input {
            InputVariant::Original(input) => {
                read_signals(input, &self.meta, &data_filter, callback)
            }
            InputVariant::UncompressedInMem(input) => {
                read_signals(input, &self.meta, &data_filter, callback)
            }
        }
    }
}

pub enum FstSignalValue<'a> {
    String(&'a [u8]),
    Real(f64),
}

fn read_hierarchy(
    input: &mut (impl Read + Seek),
    meta: &MetaData,
    mut callback: impl FnMut(FstHierarchyEntry),
) -> Result<()> {
    input.seek(SeekFrom::Start(meta.hierarchy_offset))?;
    let bytes = read_hierarchy_bytes(input, meta.hierarchy_compression)?;
    let mut input = bytes.as_slice();
    let mut handle_count = 0u32;
    while let Some(entry) = read_hierarchy_entry(&mut input, &mut handle_count)? {
        callback(entry);
    }
    Ok(())
}

fn read_signals<E>(
    input: &mut (impl Read + Seek),
    meta: &MetaData,
    filter: &DataFilter,
    mut callback: impl FnMut(u64, FstSignalHandle, FstSignalValue) -> std::result::Result<(), E>,
) -> ReadSignalsResult<E> {
    let mut reader = DataReader {
        input,
        meta,
        filter,
        callback: &mut callback,
    };
    reader.read()
}

enum UncompressGzipWrapper {
    None,
    InMemory(std::io::Cursor<Vec<u8>>),
}

/// Checks to see if the whole file is compressed in which case it is decompressed
/// into memory.
fn uncompress_gzip_wrapper(input: &mut (impl Read + Seek)) -> Result<UncompressGzipWrapper> {
    let block_tpe = read_block_tpe(input)?;
    if block_tpe != BlockType::GZipWrapper {
        // no gzip wrapper
        input.seek(SeekFrom::Start(0))?;
        Ok(UncompressGzipWrapper::None)
    } else {
        // uncompress
        let section_length = read_u64(input)?;
        // Patched: the unpacked size is checked before anything is unpacked.
        let uncompress_length = checked_len(read_u64(input)?)?;
        if section_length == 0 {
            return Err(ReaderError::NotFinishedCompressing());
        }

        // we always decompress into memory
        let mut target = vec![];
        decompress_gz_in_chunks(input, uncompress_length, &mut target)?;
        let new_input = std::io::Cursor::new(target);
        Ok(UncompressGzipWrapper::InMemory(new_input))
    }
}

// Patched: running out of input, or a stream that stops making progress, is an error (the
// original had a debug assertion and could loop for ever in a release build), and slices use
// `get`.
fn decompress_gz_in_chunks(
    input: &mut (impl Read + Seek),
    mut remaining: usize,
    target: &mut impl Write,
) -> Result<()> {
    read_gzip_header(input)?;
    let mut buf_in = vec![0u8; 32768 / 2]; // FST_GZIO_LEN
    let mut buf_out = vec![0u8; 32768 * 2]; // FST_GZIO_LEN
    let stalled = || ReaderError::Damaged("the gzip wrapper ends early");

    let mut state = miniz_oxide::inflate::stream::InflateState::new(miniz_oxide::DataFormat::Raw);
    let mut buf_in_remaining = 0;
    while remaining > 0 {
        // load more bytes into the input buffer
        let free = buf_in.get_mut(buf_in_remaining..).ok_or_else(stalled)?;
        buf_in_remaining += input.read(free)?;

        // decompress them
        let res = miniz_oxide::inflate::stream::inflate(
            &mut state,
            buf_in.get(..buf_in_remaining).ok_or_else(stalled)?,
            buf_out.as_mut_slice(),
            miniz_oxide::MZFlush::None,
        );

        match res.status {
            Ok(status) => {
                if res.bytes_consumed == 0 && res.bytes_written == 0 {
                    return Err(stalled());
                }
                // move bytes that were not consumed to the start of the buffer and update the length
                let consumed = res.bytes_consumed.min(buf_in_remaining);
                buf_in.copy_within(consumed..buf_in_remaining, 0);
                buf_in_remaining -= consumed;

                // write decompressed output
                let out_bytes = std::cmp::min(res.bytes_written, remaining);
                remaining -= out_bytes;
                target.write_all(buf_out.get(..out_bytes).ok_or_else(stalled)?)?;

                match status {
                    miniz_oxide::MZStatus::Ok => {
                        // nothing to do
                    }
                    miniz_oxide::MZStatus::StreamEnd => {
                        return Ok(());
                    }
                    miniz_oxide::MZStatus::NeedDict => {
                        return Err(ReaderError::GZipBody("needs a dictionary".to_owned()));
                    }
                }
            }
            Err(err) => {
                return Err(ReaderError::GZipBody(format!("{err:?}")));
            }
        }
    }

    Ok(())
}

#[derive(Debug)]
struct MetaData {
    header: Header,
    signals: Vec<SignalInfo>,
    data_sections: Vec<DataSectionInfo>,
    float_endian: FloatingPointEndian,
    hierarchy_compression: HierarchyCompression,
    hierarchy_offset: u64,
}

pub type Result<T> = std::result::Result<T, ReaderError>;

struct HeaderReader<R: Read + Seek> {
    input: R,
    header: Option<Header>,
    signals: Option<Vec<SignalInfo>>,
    data_sections: Vec<DataSectionInfo>,
    float_endian: FloatingPointEndian,
    hierarchy: Option<(HierarchyCompression, u64)>,
    is_incomplete: bool,
}

impl<R: Read + Seek> HeaderReader<R> {
    fn new(input: R) -> Self {
        HeaderReader {
            input,
            header: None,
            signals: None,
            data_sections: Vec::default(),
            float_endian: FloatingPointEndian::Little,
            hierarchy: None,
            is_incomplete: false,
        }
    }

    fn read_data(&mut self, tpe: &BlockType) -> Result<()> {
        let file_offset = self.input.stream_position()?;
        // this is the data section
        let section_length = read_u64(&mut self.input)?;
        let start_time = read_u64(&mut self.input)?;
        let end_time = read_u64(&mut self.input)?;
        let mem_required_for_traversal = read_u64(&mut self.input)?;

        // go to the end of the section
        self.skip(section_length, 4 * 8)?;
        let kind = DataSectionKind::from_block_type(tpe)
            .ok_or(ReaderError::Damaged("a data block has an unknown type"))?;
        let info = DataSectionInfo {
            file_offset,
            start_time,
            end_time,
            kind,
            mem_required_for_traversal,
        };

        // incomplete fst files may have start_time and end_time set to 0,
        // in which case we can infer it from the data
        if let Some(header) = self.header.as_mut() {
            if self.data_sections.is_empty() {
                self.is_incomplete = header.start_time == 0 && header.end_time == 0;
                if self.is_incomplete {
                    header.start_time = start_time;
                }
            }
            if self.is_incomplete {
                header.end_time = end_time;
            }
        }

        self.data_sections.push(info);
        Ok(())
    }

    // Patched: a section must be at least as long as what was already read of it, so each block
    // moves the reader forward. The original could seek back onto the same block for ever.
    fn skip(&mut self, section_length: u64, already_read: i64) -> Result<u64> {
        let length = i64::try_from(section_length)
            .ok()
            .filter(|len| *len >= already_read)
            .ok_or(ReaderError::Damaged("a block has an impossible length"))?;
        Ok(self.input.seek(SeekFrom::Current(length - already_read))?)
    }

    fn read_hierarchy(&mut self, compression: HierarchyCompression) -> Result<()> {
        let file_offset = self.input.stream_position()?;
        // this is the data section
        let section_length = read_u64(&mut self.input)?;
        self.skip(section_length, 8)?;
        // Patched: a second hierarchy block is an error rather than an assertion.
        if self.hierarchy.is_some() {
            return Err(ReaderError::Damaged("the file has two hierarchy blocks"));
        }
        self.hierarchy = Some((compression, file_offset));
        Ok(())
    }

    fn read(&mut self) -> Result<()> {
        loop {
            let block_tpe = match read_block_tpe(&mut self.input) {
                Err(ReaderError::Io(_)) => {
                    break;
                }
                Err(other) => return Err(other),
                Ok(tpe) => tpe,
            };

            match block_tpe {
                BlockType::Header => {
                    let (header, endian) = read_header(&mut self.input)?;
                    self.header = Some(header);
                    self.float_endian = endian;
                }
                BlockType::VcData => self.read_data(&block_tpe)?,
                BlockType::VcDataDynamicAlias => self.read_data(&block_tpe)?,
                BlockType::VcDataDynamicAlias2 => self.read_data(&block_tpe)?,
                BlockType::Blackout => {
                    // Patched: blackouts are checked but not kept; nothing here uses them.
                    read_blackout(&mut self.input)?;
                }
                BlockType::Geometry => {
                    self.signals = Some(read_geometry(&mut self.input)?);
                }
                BlockType::Hierarchy => self.read_hierarchy(HierarchyCompression::ZLib)?,
                BlockType::HierarchyLZ4 => self.read_hierarchy(HierarchyCompression::Lz4)?,
                BlockType::HierarchyLZ4Duo => self.read_hierarchy(HierarchyCompression::Lz4Duo)?,
                // Patched: a second gzip wrapper inside the file is an error, not a panic.
                BlockType::GZipWrapper => {
                    return Err(ReaderError::Damaged("a gzip wrapper inside the file"));
                }
                BlockType::Skip => {
                    let section_length = read_u64(&mut self.input)?;
                    if section_length == 0 {
                        break;
                    }
                    self.skip(section_length, 8)?;
                }
            };
        }

        if self.signals.is_none() {
            return Err(ReaderError::MissingGeometry());
        }

        if self.hierarchy.is_none() {
            return Err(ReaderError::MissingHierarchy());
        }

        Ok(())
    }

    // Patched: a missing header, geometry or hierarchy is an error rather than an unwrap.
    fn into_input_and_meta_data(mut self) -> Result<(R, MetaData)> {
        self.input.seek(SeekFrom::Start(0))?;
        let (hierarchy_compression, hierarchy_offset) =
            self.hierarchy.ok_or(ReaderError::MissingHierarchy())?;
        let meta = MetaData {
            header: self
                .header
                .ok_or(ReaderError::Damaged("the file has no header block"))?,
            signals: self.signals.ok_or(ReaderError::MissingGeometry())?,
            data_sections: self.data_sections,
            float_endian: self.float_endian,
            hierarchy_compression,
            hierarchy_offset,
        };
        Ok((self.input, meta))
    }
}

struct DataReader<
    'a,
    R: Read + Seek,
    E,
    F: FnMut(u64, FstSignalHandle, FstSignalValue) -> std::result::Result<(), E>,
> {
    input: &'a mut R,
    meta: &'a MetaData,
    filter: &'a DataFilter,
    callback: &'a mut F,
}

fn bad_changes() -> ReaderError {
    ReaderError::Damaged("the value changes are damaged")
}

/// Patched: one slot of a per-signal or per-time table, or an error when out of range.
fn slot<T>(table: &mut [T], index: usize) -> std::result::Result<&mut T, ReaderError> {
    table.get_mut(index).ok_or_else(bad_changes)
}

impl<
    R: Read + Seek,
    E,
    F: FnMut(u64, FstSignalHandle, FstSignalValue) -> std::result::Result<(), E>,
> DataReader<'_, R, E, F>
{
    // Patched throughout: the block's signal count may not exceed the file's, its offsets are
    // checked, the unpacked value changes together may not pass `MAX_UNPACKED`, and every table
    // lookup and pointer step is checked rather than indexed.
    fn read_value_changes(
        &mut self,
        section_kind: DataSectionKind,
        section_start: u64,
        section_length: u64,
        time_section_length: u64,
        time_table: &[u64],
    ) -> ReadSignalsResult<E> {
        let (max_handle, _) = read_variant_u64(&mut self.input)?;
        if max_handle > self.meta.signals.len() as u64 {
            return Err(ReaderError::Damaged("a data block has more signals than the file").into());
        }
        let vc_start = self.input.stream_position()?;
        let packtpe = ValueChangePackType::from_u8(read_u8(&mut self.input)?);
        // the chain length is right in front of the time section
        let chain_len_offset = sub(
            sub(add(section_start, section_length)?, time_section_length)?,
            8,
        )?;
        let signal_offsets = read_signal_locs(
            &mut self.input,
            chain_len_offset,
            section_kind,
            max_handle,
            vc_start,
        )?;

        // read data and create a bunch of pointers
        let mut mu: Vec<u8> = Vec::new();
        let mut head_pointer = vec![0u32; max_handle as usize];
        let mut length_remaining = vec![0u32; max_handle as usize];
        let mut scatter_pointer = vec![0u32; max_handle as usize];
        let mut tc_head = vec![0u32; std::cmp::max(1, time_table.len())];

        for signal_idx in self.filter.signals.iter_set_indices() {
            if let Some(entry) = signal_offsets.get_entry(signal_idx)? {
                // read all signal values
                self.input
                    .seek(SeekFrom::Start(add(vc_start, entry.offset)?))?;
                let mut bytes =
                    read_packed_signal_value_bytes(&mut self.input, entry.len, packtpe)?;

                // read first time delta
                let info = self
                    .meta
                    .signals
                    .get(entry.signal_idx)
                    .ok_or_else(bad_changes)?;
                let tdelta = if info.len() == 1 {
                    read_one_bit_signal_time_delta(&bytes, 0)?
                } else {
                    read_multi_bit_signal_time_delta(&bytes, 0)?
                };

                // remember where we stored the signal data and how long it is
                if mu.len().saturating_add(bytes.len()) > MAX_UNPACKED {
                    return Err(ReaderError::Limit("value changes in one block").into());
                }
                *slot(&mut head_pointer, entry.signal_idx)? = mu.len() as u32;
                *slot(&mut length_remaining, entry.signal_idx)? = bytes.len() as u32;
                mu.append(&mut bytes);

                // remember at what time step we will read this signal
                let first = *slot(&mut tc_head, tdelta)?;
                *slot(&mut scatter_pointer, entry.signal_idx)? = first;
                *slot(&mut tc_head, tdelta)? = u32::try_from(entry.signal_idx)
                    .ok()
                    .and_then(|v| v.checked_add(1))
                    .ok_or_else(bad_changes)?; // index to handle
            }
        }

        let mut buffer = Vec::new();

        for (time_id, time) in time_table.iter().enumerate() {
            // while we cannot ignore signal changes before the start of the window
            // (since the signal might retain values for multiple cycles),
            // signal changes after our window are completely useless
            if *time > self.filter.end {
                break;
            }

            let eof_error = || {
                ReaderError::Io(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "unexpected eof",
                ))
            };

            // handles cannot be zero
            while let Some(head) = tc_head.get(time_id).copied().filter(|h| *h != 0) {
                let signal_id = (head - 1) as usize; // convert handle to index
                let start = *slot(&mut head_pointer, signal_id)? as usize;
                let mut mu_slice = mu.get(start..).ok_or_else(bad_changes)?;
                let (vli, skiplen) = read_variant_u32(&mut mu_slice)?;
                let info = self.meta.signals.get(signal_id).ok_or_else(bad_changes)?;
                let signal_len = info.len();
                let signal_handle =
                    FstSignalHandle::from_index(signal_id).ok_or_else(bad_changes)?;
                let len = match signal_len {
                    1 => {
                        let value = one_bit_signal_value_to_char(vli);
                        let value_buf = [value];
                        (self.callback)(*time, signal_handle, FstSignalValue::String(&value_buf))
                            .map_err(ReadSignalsError::CallbackError)?;
                        0 // no additional bytes consumed
                    }
                    0 => {
                        let (len, skiplen2) = read_variant_u32(&mut mu_slice)?;
                        let value = mu_slice.get(..len as usize).ok_or_else(eof_error)?;
                        (self.callback)(*time, signal_handle, FstSignalValue::String(value))
                            .map_err(ReadSignalsError::CallbackError)?;
                        len.checked_add(skiplen2).ok_or_else(bad_changes)?
                    }
                    len => {
                        let signal_len = len as usize;
                        let (mut value, len) = if (vli & 1) == 0 {
                            // if bit0 is zero -> 2-state
                            let read_len = signal_len.div_ceil(8);
                            let bytes = mu_slice.get(..read_len).ok_or_else(eof_error)?;
                            multi_bit_digital_signal_to_chars(bytes, signal_len, &mut buffer);
                            (buffer.as_slice(), read_len as u32)
                        } else {
                            let value = mu_slice.get(..signal_len).ok_or_else(eof_error)?;
                            (value, len)
                        };
                        if !info.is_real() {
                            (self.callback)(*time, signal_handle, FstSignalValue::String(value))
                                .map_err(ReadSignalsError::CallbackError)?;
                            len
                        } else {
                            let value = read_f64(&mut value, self.meta.float_endian)?;
                            (self.callback)(*time, signal_handle, FstSignalValue::Real(value))
                                .map_err(ReadSignalsError::CallbackError)?;
                            len
                        }
                    }
                };

                // update pointers
                let total_skiplen = skiplen.checked_add(len).ok_or_else(bad_changes)?;
                // advance "slice" for signal values
                let head = slot(&mut head_pointer, signal_id)?;
                *head = head.checked_add(total_skiplen).ok_or_else(bad_changes)?;
                let head = *head;
                let left = slot(&mut length_remaining, signal_id)?;
                *left = left.checked_sub(total_skiplen).ok_or_else(bad_changes)?;
                let left = *left;
                // find the next signal to read in this time step
                let next = *slot(&mut scatter_pointer, signal_id)?;
                *slot(&mut tc_head, time_id)? = next;
                // invalidate pointer
                *slot(&mut scatter_pointer, signal_id)? = 0;

                // is there more data for this signal in the current block?
                if left > 0 {
                    let tdelta = if signal_len == 1 {
                        read_one_bit_signal_time_delta(&mu, head)?
                    } else {
                        read_multi_bit_signal_time_delta(&mu, head)?
                    };

                    // point to the next time step
                    let at = time_id.checked_add(tdelta).ok_or_else(bad_changes)?;
                    let following = *slot(&mut tc_head, at)?;
                    *slot(&mut scatter_pointer, signal_id)? = following;
                    *slot(&mut tc_head, at)? = head_handle(signal_id)?; // store handle
                }
            }
        }

        Ok(())
    }

    fn read(&mut self) -> ReadSignalsResult<E> {
        let sections = self.meta.data_sections.clone();
        // filter out any sections which are not in our time window
        let relevant_sections = sections
            .iter()
            .filter(|s| self.filter.end >= s.start_time && s.end_time >= self.filter.start);
        for (sec_num, section) in relevant_sections.enumerate() {
            // skip to section
            self.input.seek(SeekFrom::Start(section.file_offset))?;
            let section_length = read_u64(&mut self.input)?;

            // verify meta-data
            let start_time = read_u64(&mut self.input)?;
            let end_time = read_u64(&mut self.input)?;
            // Patched: a mismatch is an error rather than an assertion.
            if start_time != section.start_time || end_time != section.end_time {
                return Err(ReaderError::Damaged("a data block changed between reads").into());
            }
            let is_first_section = sec_num == 0;

            // read the time table
            let (time_section_length, time_table) =
                read_time_table(&mut self.input, section.file_offset, section_length)?;

            // only read frame if this is the first section and there is no other data for
            // the start time
            if is_first_section && time_table.first().is_none_or(|t| *t > start_time) {
                read_frame(
                    &mut self.input,
                    section.file_offset,
                    section_length,
                    &self.meta.signals,
                    &self.filter.signals,
                    self.meta.float_endian,
                    start_time,
                    self.callback,
                )?;
            } else {
                skip_frame(&mut self.input, section.file_offset)?;
            }

            self.read_value_changes(
                section.kind,
                section.file_offset,
                section_length,
                time_section_length,
                &time_table,
            )?;
        }

        Ok(())
    }
}

/// Patched: the handle stored for a signal index, or an error past `u32`.
fn head_handle(signal_id: usize) -> std::result::Result<u32, ReaderError> {
    u32::try_from(signal_id)
        .ok()
        .and_then(|v| v.checked_add(1))
        .ok_or_else(bad_changes)
}
