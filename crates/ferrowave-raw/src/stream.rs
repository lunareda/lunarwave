// SPDX-License-Identifier: GPL-3.0-or-later
//! Streaming, bounded `BufRead` `.raw` waveform parser with column filtering and
//! online min-max envelope downsampling (`wasm32`-clean).
//!
//! Enables loading multi-gigabyte `ngspice` Binary or ASCII `.raw` files in
//! $O(\text{selected\_signals} \times \text{max\_points})$ memory without
//! buffering the entire payload or dropping narrow transient spikes.

use std::fmt::Write as _;
use std::io::BufRead;

use ferrowave::{
    Complex64, MAX_PLOTS_PER_DATASET, MAX_POINTS_PER_SIGNAL, MAX_SIGNALS_PER_PLOT, Plot, ScaleMode,
    Signal, SignalKind, WaveformDataset,
};
use serde::{Deserialize, Serialize};

use crate::RawError;
use crate::bytes::MAX_RAW_BYTES;

/// Maximum `.raw` byte stream accepted by [`parse_raw_reader`] (2 GiB).
pub const MAX_STREAM_RAW_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Default per-signal sample cap when streaming large `.raw` files from disk.
pub const DEFAULT_DOWNSAMPLE_MAX_POINTS: usize = 32_768;
/// Maximum source points accepted when online downsampling is enabled.
pub const MAX_STREAM_SOURCE_POINTS: usize = 50_000_000;
const MAX_HEADER_LINE_BYTES: usize = 64 * 1024;

/// Options controlling streaming `.raw` parsing, column filtering, and decimation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawLoadOptions {
    /// When `Some(cap)` and a plot exceeds `cap` points, apply online min-max
    /// bucket decimation so at most `cap` samples per selected signal are stored.
    pub max_points_per_signal: Option<usize>,
    /// Optional signal allowlist (X axis column 0 is always retained).
    pub signal_filter: Option<Vec<String>>,
    /// Optional corner tag stamped onto every loaded [`Plot::corner`].
    pub corner_label: Option<String>,
    /// Maximum total bytes to consume from the input stream.
    pub max_bytes: u64,
}

impl Default for RawLoadOptions {
    fn default() -> Self {
        Self::in_memory()
    }
}

impl RawLoadOptions {
    /// Lossless in-memory load options matching [`crate::parse_raw_bytes`].
    #[must_use]
    pub const fn in_memory() -> Self {
        Self {
            max_points_per_signal: None,
            signal_filter: None,
            corner_label: None,
            max_bytes: MAX_RAW_BYTES as u64,
        }
    }

    /// Streaming defaults for large `.raw` files (2 GiB byte cap, 32k points/signal).
    #[must_use]
    pub const fn streaming_default() -> Self {
        Self {
            max_points_per_signal: Some(DEFAULT_DOWNSAMPLE_MAX_POINTS),
            signal_filter: None,
            corner_label: None,
            max_bytes: MAX_STREAM_RAW_BYTES,
        }
    }
}

/// Lightweight header metadata returned by [`inspect_raw_reader`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawPlotHeaderSummary {
    pub title: String,
    pub date: String,
    pub plot_name: String,
    pub is_complex: bool,
    pub nvars: usize,
    pub npts: usize,
    pub variables: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RawPayloadKind {
    Binary,
    Ascii,
}

#[derive(Debug, Clone)]
struct RawVarMeta {
    name: String,
    kind: SignalKind,
    log_hint: bool,
}

#[derive(Debug)]
struct RawPlotHeader {
    title: String,
    date: String,
    plot_name: String,
    is_complex: bool,
    nvars: usize,
    npts: usize,
    vars: Vec<RawVarMeta>,
    payload: RawPayloadKind,
}

struct BoundedReader<R> {
    inner: R,
    remaining: u64,
    bytes_read: u64,
}

impl<R: BufRead> BoundedReader<R> {
    const fn new(inner: R, max_bytes: u64) -> Self {
        Self {
            inner,
            remaining: max_bytes,
            bytes_read: 0,
        }
    }

    fn consume_budget(&mut self, n: u64) -> Result<(), RawError> {
        if n > self.remaining {
            return Err(RawError::LimitExceeded(
                ".raw payload exceeds configured max_bytes",
            ));
        }
        self.remaining -= n;
        self.bytes_read = self.bytes_read.saturating_add(n);
        Ok(())
    }

    fn skip_whitespace_until_eof(&mut self) -> Result<bool, RawError> {
        loop {
            let buf = self
                .inner
                .fill_buf()
                .map_err(|e| RawError::Parse(format!("failed reading .raw stream: {e}")))?;
            if buf.is_empty() {
                return Ok(false);
            }
            let ws_len = buf
                .iter()
                .take_while(|&&b| b == b'\n' || b == b'\r' || b == b' ' || b == b'\t')
                .count();
            if ws_len == 0 {
                return Ok(true);
            }
            self.consume_budget(ws_len as u64)?;
            self.inner.consume(ws_len);
        }
    }

    fn read_line_trimmed(&mut self, err_context: &str) -> Result<Option<String>, RawError> {
        let mut raw = Vec::new();
        loop {
            let (take, found_nl) = {
                let buf = self
                    .inner
                    .fill_buf()
                    .map_err(|e| RawError::Parse(format!("failed reading .raw stream: {e}")))?;
                if buf.is_empty() {
                    if raw.is_empty() {
                        return Ok(None);
                    }
                    break;
                }
                if let Some(nl_pos) = buf.iter().position(|&b| b == b'\n') {
                    let take = nl_pos + 1;
                    if raw.len().saturating_add(take) > MAX_HEADER_LINE_BYTES {
                        return Err(RawError::LimitExceeded(".raw line exceeds line cap"));
                    }
                    if let Some(slice) = buf.get(..nl_pos) {
                        raw.extend_from_slice(slice);
                    }
                    (take, true)
                } else {
                    let take = buf.len();
                    if raw.len().saturating_add(take) > MAX_HEADER_LINE_BYTES {
                        return Err(RawError::LimitExceeded(".raw line exceeds line cap"));
                    }
                    raw.extend_from_slice(buf);
                    (take, false)
                }
            };
            self.consume_budget(take as u64)?;
            self.inner.consume(take);
            if found_nl {
                break;
            }
        }
        if raw.last() == Some(&b'\r') {
            raw.pop();
        }
        let s = std::str::from_utf8(&raw).map_err(|_| RawError::Parse(err_context.to_owned()))?;
        Ok(Some(s.trim().to_owned()))
    }

    fn read_exact_bytes(&mut self, dst: &mut [u8], eof_msg: &str) -> Result<(), RawError> {
        self.consume_budget(dst.len() as u64)?;
        let mut written = 0usize;
        while written < dst.len() {
            let buf = self
                .inner
                .fill_buf()
                .map_err(|e| RawError::Parse(format!("failed reading .raw stream: {e}")))?;
            if buf.is_empty() {
                return Err(RawError::Parse(eof_msg.to_owned()));
            }
            let need = dst.len() - written;
            let take = need.min(buf.len());
            if let (Some(src), Some(out)) = (buf.get(..take), dst.get_mut(written..written + take))
            {
                out.copy_from_slice(src);
            }
            self.inner.consume(take);
            written += take;
        }
        Ok(())
    }

    fn skip_exact_bytes(&mut self, mut count: u64, eof_msg: &str) -> Result<(), RawError> {
        self.consume_budget(count)?;
        while count > 0 {
            let buf = self
                .inner
                .fill_buf()
                .map_err(|e| RawError::Parse(format!("failed reading .raw stream: {e}")))?;
            if buf.is_empty() {
                return Err(RawError::Parse(eof_msg.to_owned()));
            }
            let take = usize::try_from(count).unwrap_or(usize::MAX).min(buf.len());
            self.inner.consume(take);
            count -= take as u64;
        }
        Ok(())
    }
}

/// Inspect headers and variable lists of a `.raw` stream without materializing samples.
pub fn inspect_raw_reader<R: BufRead>(
    reader: R,
    max_bytes: u64,
) -> Result<Vec<RawPlotHeaderSummary>, RawError> {
    let mut br = BoundedReader::new(reader, max_bytes);
    let mut summaries = Vec::new();

    while br.skip_whitespace_until_eof()? {
        if summaries.len() >= MAX_PLOTS_PER_DATASET {
            return Err(RawError::LimitExceeded(
                "plot count exceeds MAX_PLOTS_PER_DATASET",
            ));
        }
        let header = parse_header_stream(&mut br, true)?;
        match header.payload {
            RawPayloadKind::Binary => {
                let stride = if header.is_complex { 16_u64 } else { 8_u64 };
                let total = (header.nvars as u64)
                    .checked_mul(header.npts as u64)
                    .and_then(|n| n.checked_mul(stride))
                    .ok_or(RawError::LimitExceeded("binary byte size overflow"))?;
                br.skip_exact_bytes(total, "truncated Binary payload in .raw file")?;
            }
            RawPayloadKind::Ascii => {
                skip_ascii_payload(&mut br, &header)?;
            }
        }
        summaries.push(RawPlotHeaderSummary {
            title: header.title,
            date: header.date,
            plot_name: header.plot_name,
            is_complex: header.is_complex,
            nvars: header.nvars,
            npts: header.npts,
            variables: header.vars.into_iter().map(|v| v.name).collect(),
        });
    }

    if summaries.is_empty() {
        return Err(if br.bytes_read == 0 {
            RawError::Parse("empty .raw buffer".to_owned())
        } else {
            RawError::Parse("no plots found in .raw data".to_owned())
        });
    }
    Ok(summaries)
}

/// Parse an `ngspice` Binary or ASCII `.raw` stream into a [`WaveformDataset`] with optional
/// signal filtering and online min-max envelope decimation.
pub fn parse_raw_reader<R: BufRead>(
    reader: R,
    opts: &RawLoadOptions,
) -> Result<WaveformDataset, RawError> {
    let mut br = BoundedReader::new(reader, opts.max_bytes);
    let mut dataset = WaveformDataset::new();
    let allow_streaming_npts = opts.max_points_per_signal.is_some();

    while br.skip_whitespace_until_eof()? {
        if dataset.plots.len() >= MAX_PLOTS_PER_DATASET {
            return Err(RawError::LimitExceeded(
                "plot count exceeds MAX_PLOTS_PER_DATASET",
            ));
        }
        let header = parse_header_stream(&mut br, allow_streaming_npts)?;
        let plot = parse_plot_payload(&mut br, &header, opts)?;
        dataset.push_plot(plot)?;
    }

    if dataset.plots.is_empty() {
        return Err(if br.bytes_read == 0 {
            RawError::Parse("empty .raw buffer".to_owned())
        } else {
            RawError::Parse("no plots found in .raw data".to_owned())
        });
    }
    Ok(dataset)
}

/// Stream a `.raw` file directly from disk with [`RawLoadOptions`].
#[cfg(not(target_arch = "wasm32"))]
pub fn parse_raw_file(
    path: &std::path::Path,
    opts: &RawLoadOptions,
) -> Result<WaveformDataset, RawError> {
    let file = std::fs::File::open(path)
        .map_err(|e| RawError::Parse(format!("failed to open {}: {e}", path.display())))?;
    let reader = std::io::BufReader::with_capacity(64 * 1024, file);
    parse_raw_reader(reader, opts)
}

fn parse_header_stream<R: BufRead>(
    br: &mut BoundedReader<R>,
    allow_streaming_npts: bool,
) -> Result<RawPlotHeader, RawError> {
    let mut title = String::new();
    let mut date = String::new();
    let mut plot_name = String::new();
    let mut is_complex = false;
    let mut nvars: Option<usize> = None;
    let mut npts: Option<usize> = None;
    let mut vars: Vec<RawVarMeta> = Vec::new();
    let mut in_variables = false;

    while let Some(trimmed) = br.read_line_trimmed("non-UTF8 bytes in .raw header")? {
        if trimmed.eq_ignore_ascii_case("Binary:") || trimmed.eq_ignore_ascii_case("Values:") {
            let payload = if trimmed.eq_ignore_ascii_case("Binary:") {
                RawPayloadKind::Binary
            } else {
                RawPayloadKind::Ascii
            };
            let nvars_val = nvars.ok_or_else(|| {
                RawError::Parse("missing `No. Variables:` header in .raw".to_owned())
            })?;
            let npts_val = npts.ok_or_else(|| {
                RawError::Parse("missing `No. Points:` header in .raw".to_owned())
            })?;
            if nvars_val == 0 {
                return Err(RawError::Parse(
                    "plot must declare at least 1 variable".to_owned(),
                ));
            }
            if nvars_val > MAX_SIGNALS_PER_PLOT {
                return Err(RawError::LimitExceeded(
                    ".raw variable count exceeds MAX_SIGNALS_PER_PLOT",
                ));
            }
            let max_pts = if allow_streaming_npts {
                MAX_STREAM_SOURCE_POINTS
            } else {
                MAX_POINTS_PER_SIGNAL
            };
            if npts_val > max_pts {
                return Err(RawError::LimitExceeded(
                    ".raw point count exceeds MAX_POINTS_PER_SIGNAL",
                ));
            }
            if vars.len() != nvars_val {
                return Err(RawError::Parse(format!(
                    "declared {nvars_val} variables, but parsed {} entries",
                    vars.len()
                )));
            }
            return Ok(RawPlotHeader {
                title,
                date,
                plot_name,
                is_complex,
                nvars: nvars_val,
                npts: npts_val,
                vars,
                payload,
            });
        }

        if in_variables {
            if trimmed.is_empty() {
                continue;
            }
            if let Some(meta) = parse_variable_line(&trimmed, vars.len())? {
                if vars.len() >= MAX_SIGNALS_PER_PLOT {
                    return Err(RawError::LimitExceeded(
                        ".raw variable count exceeds MAX_SIGNALS_PER_PLOT",
                    ));
                }
                vars.push(meta);
                continue;
            }
        }

        if trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = strip_prefix_ci(&trimmed, "Title:") {
            title = rest.trim().to_owned();
        } else if let Some(rest) = strip_prefix_ci(&trimmed, "Date:") {
            date = rest.trim().to_owned();
        } else if let Some(rest) = strip_prefix_ci(&trimmed, "Plotname:") {
            plot_name = rest.trim().to_owned();
        } else if let Some(rest) = strip_prefix_ci(&trimmed, "Flags:") {
            for tok in rest.split_ascii_whitespace() {
                if tok.eq_ignore_ascii_case("complex") {
                    is_complex = true;
                }
            }
        } else if let Some(rest) = strip_prefix_ci(&trimmed, "No. Variables:") {
            let parsed = rest
                .trim()
                .parse::<usize>()
                .map_err(|_| RawError::Parse(format!("invalid No. Variables `{rest}`")))?;
            nvars = Some(parsed);
        } else if let Some(rest) = strip_prefix_ci(&trimmed, "No. Points:") {
            let parsed = rest
                .trim()
                .parse::<usize>()
                .map_err(|_| RawError::Parse(format!("invalid No. Points `{rest}`")))?;
            npts = Some(parsed);
        } else if strip_prefix_ci(&trimmed, "Variables:").is_some() {
            in_variables = true;
        }
    }

    Err(RawError::Parse(
        "unexpected EOF before `Binary:` or `Values:` marker".to_owned(),
    ))
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        s.get(prefix.len()..)
    } else {
        None
    }
}

fn parse_variable_line(trimmed: &str, expected_idx: usize) -> Result<Option<RawVarMeta>, RawError> {
    let mut parts = trimmed.split_ascii_whitespace();
    let Some(idx_str) = parts.next() else {
        return Ok(None);
    };
    let idx = idx_str
        .parse::<usize>()
        .map_err(|_| RawError::Parse(format!("invalid variable index `{idx_str}`")))?;
    if idx != expected_idx {
        return Err(RawError::Parse(format!(
            "expected variable index {expected_idx}, found {idx}"
        )));
    }
    let name = parts
        .next()
        .ok_or_else(|| RawError::Parse(format!("missing variable name on line `{trimmed}`")))?
        .to_owned();
    let type_str = parts.next().unwrap_or("generic");
    let kind = SignalKind::from_spice_type(type_str);
    let log_hint = parts.any(|tok| tok.eq_ignore_ascii_case("grid=3"));
    Ok(Some(RawVarMeta {
        name,
        kind,
        log_hint,
    }))
}

fn signal_matches_filter(var_name: &str, allow: &[String]) -> bool {
    let var_lower = var_name.trim().to_ascii_lowercase();
    let bare_var = var_lower
        .strip_prefix("v(")
        .and_then(|r| r.strip_suffix(')'))
        .unwrap_or(&var_lower);
    allow.iter().any(|entry| {
        let q = entry.trim().to_ascii_lowercase();
        if q.is_empty() {
            return false;
        }
        let bare_q = q
            .strip_prefix("v(")
            .and_then(|r| r.strip_suffix(')'))
            .unwrap_or(&q);
        var_lower == q || bare_var == bare_q
    })
}

fn build_column_selection(
    vars: &[RawVarMeta],
    filter: Option<&[String]>,
) -> (Vec<usize>, Vec<Option<usize>>) {
    let mut selected_raw_indices = Vec::new();
    let mut map = vec![None; vars.len()];
    for (raw_idx, meta) in vars.iter().enumerate() {
        let keep = raw_idx == 0 || filter.is_none_or(|f| signal_matches_filter(&meta.name, f));
        if keep {
            let sel_idx = selected_raw_indices.len();
            selected_raw_indices.push(raw_idx);
            if let Some(slot) = map.get_mut(raw_idx) {
                *slot = Some(sel_idx);
            }
        }
    }
    (selected_raw_indices, map)
}

#[derive(Clone, Copy)]
enum SampleVal {
    Real(f64),
    Complex(Complex64),
}

impl SampleVal {
    fn key(self) -> f64 {
        match self {
            Self::Real(v) => v,
            Self::Complex(c) => c.magnitude(),
        }
    }
}

#[derive(Clone, Copy)]
struct BucketExtremum {
    min_val: SampleVal,
    min_key: f64,
    min_pt: usize,
    max_val: SampleVal,
    max_key: f64,
    max_pt: usize,
}

impl BucketExtremum {
    fn new(val: SampleVal, pt: usize) -> Self {
        let k = val.key();
        Self {
            min_val: val,
            min_key: k,
            min_pt: pt,
            max_val: val,
            max_key: k,
            max_pt: pt,
        }
    }

    fn update(&mut self, val: SampleVal, pt: usize) {
        let k = val.key();
        if !k.is_finite() {
            return;
        }
        if !self.min_key.is_finite() || k < self.min_key {
            self.min_val = val;
            self.min_key = k;
            self.min_pt = pt;
        }
        if !self.max_key.is_finite() || k > self.max_key {
            self.max_val = val;
            self.max_key = k;
            self.max_pt = pt;
        }
    }
}

struct StreamAccumulator {
    is_complex: bool,
    selected_count: usize,
    real_cols: Vec<Vec<f64>>,
    cplx_cols: Vec<Vec<Complex64>>,
    downsample_buckets: Option<usize>,
    total_npts: usize,
    cur_bucket: usize,
    bucket_count: usize,
    x_first: SampleVal,
    x_last: SampleVal,
    y_extrema: Vec<BucketExtremum>,
}

impl StreamAccumulator {
    fn new(
        is_complex: bool,
        selected_count: usize,
        npts: usize,
        max_points: Option<usize>,
    ) -> Self {
        let downsample_buckets = max_points
            .map(|c| c.clamp(2, MAX_POINTS_PER_SIGNAL))
            .filter(|&cap| npts > cap)
            .map(|cap| (cap / 2).max(1));
        let did_downsample = downsample_buckets.is_some();
        let reserve = downsample_buckets.map_or(npts, |b| b.saturating_mul(2));
        let real_cols = if is_complex {
            Vec::new()
        } else {
            (0..selected_count)
                .map(|_| Vec::with_capacity(reserve))
                .collect()
        };
        let cplx_cols = if is_complex {
            (0..selected_count)
                .map(|_| Vec::with_capacity(reserve))
                .collect()
        } else {
            Vec::new()
        };
        let zero = if is_complex {
            SampleVal::Complex(Complex64::new(0.0, 0.0))
        } else {
            SampleVal::Real(0.0)
        };
        let _ = did_downsample;
        Self {
            is_complex,
            selected_count,
            real_cols,
            cplx_cols,
            downsample_buckets,
            total_npts: npts,
            cur_bucket: 0,
            bucket_count: 0,
            x_first: zero,
            x_last: zero,
            y_extrema: Vec::with_capacity(selected_count.saturating_sub(1)),
        }
    }

    const fn is_downsampled(&self) -> bool {
        self.downsample_buckets.is_some()
    }

    fn push_raw_sample(&mut self, col_idx: usize, val: SampleVal) {
        match (self.is_complex, val) {
            (true, SampleVal::Complex(c)) => {
                if let Some(col) = self.cplx_cols.get_mut(col_idx) {
                    col.push(c);
                }
            }
            (false, SampleVal::Real(v)) => {
                if let Some(col) = self.real_cols.get_mut(col_idx) {
                    col.push(v);
                }
            }
            _ => {}
        }
    }

    fn record_point(&mut self, pt: usize, row: &[SampleVal]) {
        let Some(num_buckets) = self.downsample_buckets else {
            for (col_idx, &val) in row.iter().enumerate() {
                self.push_raw_sample(col_idx, val);
            }
            return;
        };

        let bucket = ((pt as u128).saturating_mul(num_buckets as u128)
            / (self.total_npts.max(1) as u128)) as usize;
        if self.bucket_count > 0 && bucket != self.cur_bucket {
            self.flush_bucket();
        }

        let Some(&x_val) = row.first() else {
            return;
        };
        if self.bucket_count == 0 {
            self.cur_bucket = bucket;
            self.bucket_count = 1;
            self.x_first = x_val;
            self.x_last = x_val;
            self.y_extrema.clear();
            for &y in row.iter().skip(1) {
                self.y_extrema.push(BucketExtremum::new(y, pt));
            }
        } else {
            self.bucket_count += 1;
            self.x_last = x_val;
            for (y_slot, &y) in self.y_extrema.iter_mut().zip(row.iter().skip(1)) {
                y_slot.update(y, pt);
            }
        }
    }

    fn flush_bucket(&mut self) {
        if self.bucket_count == 0 {
            return;
        }
        let extrema = std::mem::take(&mut self.y_extrema);
        if self.bucket_count == 1 {
            self.push_raw_sample(0, self.x_first);
            for (idx, ex) in extrema.iter().enumerate() {
                self.push_raw_sample(idx + 1, ex.min_val);
            }
        } else {
            self.push_raw_sample(0, self.x_first);
            self.push_raw_sample(0, self.x_last);
            for (idx, ex) in extrema.iter().enumerate() {
                if ex.min_pt <= ex.max_pt {
                    self.push_raw_sample(idx + 1, ex.min_val);
                    self.push_raw_sample(idx + 1, ex.max_val);
                } else {
                    self.push_raw_sample(idx + 1, ex.max_val);
                    self.push_raw_sample(idx + 1, ex.min_val);
                }
            }
        }
        self.bucket_count = 0;
        let _ = self.selected_count;
    }

    fn finish(mut self, metas: &[&RawVarMeta]) -> Vec<Signal> {
        self.flush_bucket();
        if self.is_complex {
            metas
                .iter()
                .zip(self.cplx_cols)
                .map(|(meta, data)| Signal::new_complex(meta.name.clone(), meta.kind, data))
                .collect()
        } else {
            metas
                .iter()
                .zip(self.real_cols)
                .map(|(meta, data)| Signal::new_real(meta.name.clone(), meta.kind, data))
                .collect()
        }
    }
}

fn parse_plot_payload<R: BufRead>(
    br: &mut BoundedReader<R>,
    header: &RawPlotHeader,
    opts: &RawLoadOptions,
) -> Result<Plot, RawError> {
    let (selected_indices, raw_to_selected) =
        build_column_selection(&header.vars, opts.signal_filter.as_deref());
    let selected_metas: Vec<&RawVarMeta> = selected_indices
        .iter()
        .filter_map(|&idx| header.vars.get(idx))
        .collect();
    let mut acc = StreamAccumulator::new(
        header.is_complex,
        selected_indices.len(),
        header.npts,
        opts.max_points_per_signal,
    );

    match header.payload {
        RawPayloadKind::Binary => {
            let stride = if header.is_complex { 16_usize } else { 8_usize };
            let point_bytes = header
                .nvars
                .checked_mul(stride)
                .ok_or(RawError::LimitExceeded("binary sample count overflow"))?;
            let mut row_buf = vec![0_u8; point_bytes];
            let mut row_vals = Vec::with_capacity(selected_indices.len());
            for pt in 0..header.npts {
                br.read_exact_bytes(&mut row_buf, "truncated Binary payload in .raw file")?;
                row_vals.clear();
                for &raw_idx in &selected_indices {
                    let off = raw_idx * stride;
                    if header.is_complex {
                        let re_bytes: [u8; 8] = row_buf
                            .get(off..off + 8)
                            .and_then(|s| s.try_into().ok())
                            .ok_or_else(|| RawError::Parse("truncated complex sample".into()))?;
                        let im_bytes: [u8; 8] = row_buf
                            .get(off + 8..off + 16)
                            .and_then(|s| s.try_into().ok())
                            .ok_or_else(|| RawError::Parse("truncated complex sample".into()))?;
                        row_vals.push(SampleVal::Complex(Complex64::new(
                            f64::from_le_bytes(re_bytes),
                            f64::from_le_bytes(im_bytes),
                        )));
                    } else {
                        let arr: [u8; 8] = row_buf
                            .get(off..off + 8)
                            .and_then(|s| s.try_into().ok())
                            .ok_or_else(|| RawError::Parse("truncated f64 sample".into()))?;
                        row_vals.push(SampleVal::Real(f64::from_le_bytes(arr)));
                    }
                }
                acc.record_point(pt, &row_vals);
            }
        }
        RawPayloadKind::Ascii => {
            let zero = if header.is_complex {
                SampleVal::Complex(Complex64::new(0.0, 0.0))
            } else {
                SampleVal::Real(0.0)
            };
            let mut row_vals = vec![zero; selected_indices.len()];
            for pt in 0..header.npts {
                let first_line = read_next_nonempty_ascii_line(br)?.ok_or_else(|| {
                    RawError::Parse(format!(
                        "unexpected EOF in ASCII Values section at point {pt}"
                    ))
                })?;
                let mut parts = first_line.split_ascii_whitespace();
                let idx_tok = parts
                    .next()
                    .ok_or_else(|| RawError::Parse("missing point index in Values".to_owned()))?;
                let parsed_pt = idx_tok.parse::<usize>().map_err(|_| {
                    RawError::Parse(format!("invalid ASCII point index `{idx_tok}`"))
                })?;
                if parsed_pt != pt {
                    return Err(RawError::Parse(format!(
                        "expected ASCII point index {pt}, found {parsed_pt}"
                    )));
                }
                let val0_tok = parts.next().ok_or_else(|| {
                    RawError::Parse(format!("missing variable 0 value at point {pt}"))
                })?;
                let v0 = parse_ascii_sample(header.is_complex, val0_tok)?;
                if let Some(Some(sel)) = raw_to_selected.first()
                    && let Some(slot) = row_vals.get_mut(*sel)
                {
                    *slot = v0;
                }

                for var_idx in 1..header.nvars {
                    let val_line = read_next_nonempty_ascii_line(br)?.ok_or_else(|| {
                        RawError::Parse(format!(
                            "unexpected EOF reading variable {var_idx} at point {pt}"
                        ))
                    })?;
                    let tok = val_line
                        .split_ascii_whitespace()
                        .next()
                        .ok_or_else(|| RawError::Parse("empty ASCII sample line".to_owned()))?;
                    let sample = parse_ascii_sample(header.is_complex, tok)?;
                    if let Some(Some(sel)) = raw_to_selected.get(var_idx)
                        && let Some(slot) = row_vals.get_mut(*sel)
                    {
                        *slot = sample;
                    }
                }
                acc.record_point(pt, &row_vals);
            }
        }
    }

    let downsampled = acc.is_downsampled();
    let signals = acc.finish(&selected_metas);
    Ok(build_plot(
        header,
        signals,
        opts.corner_label.clone(),
        Some(header.npts),
        downsampled,
    ))
}

fn skip_ascii_payload<R: BufRead>(
    br: &mut BoundedReader<R>,
    header: &RawPlotHeader,
) -> Result<(), RawError> {
    for pt in 0..header.npts {
        let first_line = read_next_nonempty_ascii_line(br)?.ok_or_else(|| {
            RawError::Parse(format!(
                "unexpected EOF in ASCII Values section at point {pt}"
            ))
        })?;
        let mut parts = first_line.split_ascii_whitespace();
        let idx_tok = parts
            .next()
            .ok_or_else(|| RawError::Parse("missing point index in Values".to_owned()))?;
        let parsed_pt = idx_tok
            .parse::<usize>()
            .map_err(|_| RawError::Parse(format!("invalid ASCII point index `{idx_tok}`")))?;
        if parsed_pt != pt {
            return Err(RawError::Parse(format!(
                "expected ASCII point index {pt}, found {parsed_pt}"
            )));
        }
        let _ = parts
            .next()
            .ok_or_else(|| RawError::Parse(format!("missing variable 0 value at point {pt}")))?;
        for var_idx in 1..header.nvars {
            let _ = read_next_nonempty_ascii_line(br)?.ok_or_else(|| {
                RawError::Parse(format!(
                    "unexpected EOF reading variable {var_idx} at point {pt}"
                ))
            })?;
        }
    }
    Ok(())
}

fn read_next_nonempty_ascii_line<R: BufRead>(
    br: &mut BoundedReader<R>,
) -> Result<Option<String>, RawError> {
    while let Some(trimmed) = br.read_line_trimmed("non-UTF8 bytes in ASCII .raw values")? {
        if !trimmed.is_empty() {
            return Ok(Some(trimmed));
        }
    }
    Ok(None)
}

fn parse_ascii_sample(is_complex: bool, token: &str) -> Result<SampleVal, RawError> {
    if is_complex {
        let (re_str, im_str) = token.split_once(',').ok_or_else(|| {
            RawError::Parse(format!("expected `re,im` complex token, got `{token}`"))
        })?;
        let re = re_str
            .trim()
            .parse::<f64>()
            .map_err(|_| RawError::Parse(format!("invalid real part `{re_str}`")))?;
        let im = im_str
            .trim()
            .parse::<f64>()
            .map_err(|_| RawError::Parse(format!("invalid imag part `{im_str}`")))?;
        Ok(SampleVal::Complex(Complex64::new(re, im)))
    } else {
        let val = token
            .trim()
            .parse::<f64>()
            .map_err(|_| RawError::Parse(format!("invalid real sample `{token}`")))?;
        Ok(SampleVal::Real(val))
    }
}

fn build_plot(
    header: &RawPlotHeader,
    signals: Vec<Signal>,
    corner: Option<String>,
    source_points: Option<usize>,
    downsampled: bool,
) -> Plot {
    let x_meta = header.vars.first();
    let default_x_scale = if x_meta.is_some_and(|m| m.kind == SignalKind::Frequency || m.log_hint)
        || header
            .plot_name
            .to_ascii_lowercase()
            .contains("ac analysis")
    {
        ScaleMode::Log10
    } else {
        ScaleMode::Linear
    };
    let mut plot_name = header.plot_name.clone();
    if let Some(c) = corner.as_deref().map(str::trim).filter(|s| !s.is_empty())
        && !plot_name.is_empty()
    {
        let _ = write!(plot_name, " [{c}]");
    }
    Plot {
        title: header.title.clone(),
        plot_name,
        date: header.date.clone(),
        x_index: 0,
        default_x_scale,
        signals,
        corner: corner
            .map(|c| c.trim().to_owned())
            .filter(|c| !c.is_empty()),
        source_points,
        downsampled,
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn encode_binary_plot(
        plot_name: &str,
        flags: &str,
        vars: &[(&str, &str, &str)],
        points_real: &[Vec<f64>],
        points_cplx: &[Vec<Complex64>],
    ) -> Vec<u8> {
        let npts = if points_cplx.is_empty() {
            points_real.len()
        } else {
            points_cplx.len()
        };
        let mut hdr = format!(
            "Title: * Stream Test\nDate: Mon Jan 01 00:00:00 2026\nPlotname: {plot_name}\nFlags: {flags}\nNo. Variables: {}\nNo. Points: {npts}\nVariables:\n",
            vars.len()
        );
        for (idx, (name, ty, extra)) in vars.iter().enumerate() {
            if extra.is_empty() {
                let _ = writeln!(hdr, "\t{idx}\t{name}\t{ty}");
            } else {
                let _ = writeln!(hdr, "\t{idx}\t{name}\t{ty}\t{extra}");
            }
        }
        hdr.push_str("Binary:\n");
        let mut out = hdr.into_bytes();
        if points_cplx.is_empty() {
            for pt in points_real {
                for &v in pt {
                    out.extend_from_slice(&v.to_le_bytes());
                }
            }
        } else {
            for pt in points_cplx {
                for &c in pt {
                    out.extend_from_slice(&c.re.to_le_bytes());
                    out.extend_from_slice(&c.im.to_le_bytes());
                }
            }
        }
        out
    }

    #[test]
    fn streams_binary_and_ascii_multi_plot_with_corner_tags()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut bin_raw = encode_binary_plot(
            "Operating Point",
            "real",
            &[("v(in)", "voltage", ""), ("i(v1)", "current", "")],
            &[vec![3.3, -1.2e-3]],
            &[],
        );
        bin_raw.extend_from_slice(&encode_binary_plot(
            "AC Analysis",
            "complex",
            &[
                ("frequency", "frequency", "grid=3"),
                ("v(out)", "voltage", ""),
            ],
            &[],
            &[
                vec![Complex64::new(100.0, 0.0), Complex64::new(1.0, -0.01)],
                vec![Complex64::new(10_000.0, 0.0), Complex64::new(0.5, -0.5)],
            ],
        ));

        let opts = RawLoadOptions {
            corner_label: Some("tt".to_owned()),
            ..RawLoadOptions::in_memory()
        };
        let bin_ds = parse_raw_reader(Cursor::new(&bin_raw), &opts)?;
        assert_eq!(bin_ds.plots.len(), 2);
        assert_eq!(bin_ds.plots[0].corner.as_deref(), Some("tt"));
        assert_eq!(bin_ds.plots[0].plot_name, "Operating Point [tt]");
        assert!(!bin_ds.plots[0].downsampled);
        assert_eq!(bin_ds.plots[0].source_points, Some(1));
        assert_eq!(bin_ds.plots[1].default_x_scale, ScaleMode::Log10);
        assert_eq!(bin_ds.plots[1].corner.as_deref(), Some("tt"));

        let ascii_raw = "\
Title: * Multi ASCII
Plotname: Transient Analysis
Flags: real
No. Variables: 2
No. Points: 3
Variables:
\t0\ttime\ttime
\t1\tv(out)\tvoltage
Values:
0\t0.0
\t0.0
1\t1.0e-3
\t1.65
2\t2.0e-3
\t3.3

Title: * Multi ASCII
Plotname: AC Analysis
Flags: complex
No. Variables: 2
No. Points: 2
Variables:
\t0\tfrequency\tfrequency\tgrid=3
\t1\tv(out)\tvoltage
Values:
0\t1.0e2,0.0
\t1.0,0.0
1\t1.0e4,0.0
\t0.5,-0.5
";
        let ascii_ds = parse_raw_reader(Cursor::new(ascii_raw.as_bytes()), &opts)?;
        assert_eq!(ascii_ds.plots.len(), 2);
        assert_eq!(ascii_ds.plots[0].point_count(), 3);
        assert_eq!(ascii_ds.plots[0].corner.as_deref(), Some("tt"));
        assert_eq!(
            ascii_ds.plots[1]
                .signal_by_name("v(out)")
                .and_then(|(_, s)| s.data.complex_at(1)),
            Some(Complex64::new(0.5, -0.5))
        );
        Ok(())
    }

    #[test]
    fn online_minmax_decimation_preserves_spikes_and_monotonic_equal_lengths()
    -> Result<(), Box<dyn std::error::Error>> {
        let total_pts = 2_000usize;
        let mut rows = Vec::with_capacity(total_pts);
        for i in 0..total_pts {
            let t = (i as f64) * 1e-6;
            let pulse = if i == 777 {
                9.5
            } else if i == 1_333 {
                -4.2
            } else {
                0.25 * ((i as f64) * 0.01).sin()
            };
            let ramp = (i as f64) / (total_pts as f64);
            rows.push(vec![t, pulse, ramp]);
        }
        let bin_raw = encode_binary_plot(
            "Transient Analysis",
            "real",
            &[
                ("time", "time", ""),
                ("v(pulse)", "voltage", ""),
                ("v(ramp)", "voltage", ""),
            ],
            &rows,
            &[],
        );

        let opts = RawLoadOptions {
            max_points_per_signal: Some(128),
            signal_filter: None,
            corner_label: Some("ff".to_owned()),
            max_bytes: MAX_STREAM_RAW_BYTES,
        };
        let ds = parse_raw_reader(Cursor::new(&bin_raw), &opts)?;
        assert_eq!(ds.plots.len(), 1);
        let plot = ds.plots.first().ok_or("missing plot")?;
        assert!(plot.downsampled);
        assert_eq!(plot.source_points, Some(total_pts));
        assert!(plot.point_count() <= 128);
        assert!(plot.point_count() >= 64);

        let xs = plot.x_values().ok_or("missing x")?;
        let (_, pulse_sig) = plot.signal_by_name("v(pulse)").ok_or("missing pulse")?;
        let (_, ramp_sig) = plot.signal_by_name("v(ramp)").ok_or("missing ramp")?;
        let ferrowave::SignalData::Real(pulse_ys) = &pulse_sig.data else {
            return Err("expected real pulse signal".into());
        };
        let ferrowave::SignalData::Real(ramp_ys) = &ramp_sig.data else {
            return Err("expected real ramp signal".into());
        };
        assert_eq!(xs.len(), pulse_ys.len());
        assert_eq!(xs.len(), ramp_ys.len());
        assert!(xs.windows(2).all(|w| w[0] <= w[1]));

        let max_v = pulse_ys.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let min_v = pulse_ys.iter().copied().fold(f64::INFINITY, f64::min);
        assert!((max_v - 9.5).abs() < 1e-12, "lost positive spike: {max_v}");
        assert!(
            (min_v - (-4.2)).abs() < 1e-12,
            "lost negative spike: {min_v}"
        );

        // ASCII decimation also preserves narrow spikes and monotonic X.
        let ascii_pts = 400usize;
        let mut ascii = format!(
            "Title: * ASCII Spike\nPlotname: Transient Analysis\nFlags: real\nNo. Variables: 2\nNo. Points: {ascii_pts}\nVariables:\n\t0\ttime\ttime\n\t1\tv(out)\tvoltage\nValues:\n"
        );
        for i in 0..ascii_pts {
            let t = (i as f64) * 1e-6;
            let y = if i == 199 { 7.75 } else { 0.0 };
            let _ = writeln!(ascii, "{i}\t{t:.6e}\n\t{y:.6e}");
        }
        let ascii_opts = RawLoadOptions {
            max_points_per_signal: Some(40),
            ..RawLoadOptions::streaming_default()
        };
        let ascii_ds = parse_raw_reader(Cursor::new(ascii.as_bytes()), &ascii_opts)?;
        let ap = &ascii_ds.plots[0];
        assert!(ap.downsampled);
        assert_eq!(ap.source_points, Some(ascii_pts));
        assert!(ap.point_count() <= 40);
        let axs = ap.x_values().ok_or("missing ascii x")?;
        assert!(axs.windows(2).all(|w| w[0] <= w[1]));
        let (_, out_sig) = ap.signal_by_name("v(out)").ok_or("missing v(out)")?;
        let ferrowave::SignalData::Real(ays) = &out_sig.data else {
            return Err("expected real ascii signal".into());
        };
        assert_eq!(axs.len(), ays.len());
        let amax = ays.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        assert!((amax - 7.75).abs() < 1e-9, "lost ascii spike: {amax}");
        Ok(())
    }

    #[test]
    fn signal_filter_keeps_x_col_zero_and_selected_signals_only()
    -> Result<(), Box<dyn std::error::Error>> {
        let bin_raw = encode_binary_plot(
            "Transient Analysis",
            "real",
            &[
                ("time", "time", ""),
                ("v(in)", "voltage", ""),
                ("v(out)", "voltage", ""),
                ("i(r1)", "current", ""),
            ],
            &[vec![0.0, 1.0, 0.1, 1e-3], vec![1e-3, 1.0, 0.9, 1e-4]],
            &[],
        );

        let opts = RawLoadOptions {
            signal_filter: Some(vec!["out".to_owned(), "i(r1)".to_owned()]),
            ..RawLoadOptions::in_memory()
        };
        let ds = parse_raw_reader(Cursor::new(&bin_raw), &opts)?;
        let plot = &ds.plots[0];
        let names: Vec<&str> = plot.signals.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["time", "v(out)", "i(r1)"]);
        assert_eq!(plot.x_index, 0);
        Ok(())
    }

    #[test]
    fn inspect_raw_reader_reads_headers_without_materializing_samples_and_enforces_caps()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut raw = encode_binary_plot(
            "Transient Analysis",
            "real",
            &[("time", "time", ""), ("v(out)", "voltage", "")],
            &[vec![0.0, 0.0], vec![1e-3, 2.5]],
            &[],
        );
        raw.extend_from_slice(
            b"\nTitle: * Second\nPlotname: Operating Point\nFlags: real\nNo. Variables: 2\nNo. Points: 1\nVariables:\n\t0\tv(a)\tvoltage\n\t1\tv(b)\tvoltage\nValues:\n0\t1.2\n\t2.4\n",
        );

        let summaries = inspect_raw_reader(Cursor::new(&raw), MAX_STREAM_RAW_BYTES)?;
        assert_eq!(summaries.len(), 2);
        assert_eq!(summaries[0].plot_name, "Transient Analysis");
        assert_eq!(summaries[0].nvars, 2);
        assert_eq!(summaries[0].npts, 2);
        assert!(!summaries[0].is_complex);
        assert_eq!(summaries[0].variables, vec!["time", "v(out)"]);
        assert_eq!(summaries[1].plot_name, "Operating Point");
        assert_eq!(summaries[1].variables, vec!["v(a)", "v(b)"]);

        // Byte cap exceeded -> LimitExceeded
        let byte_cap_err = parse_raw_reader(
            Cursor::new(&raw),
            &RawLoadOptions {
                max_bytes: 32,
                ..RawLoadOptions::streaming_default()
            },
        );
        assert!(matches!(byte_cap_err, Err(RawError::LimitExceeded(_))));

        // Exceeding MAX_STREAM_SOURCE_POINTS -> LimitExceeded
        let huge_stream_hdr = b"Title: x\nPlotname: tran\nFlags: real\nNo. Variables: 2\nNo. Points: 50000001\nVariables:\n\t0\ttime\ttime\n\t1\tv(1)\tvoltage\nBinary:\n";
        let pts_cap_err = parse_raw_reader(
            Cursor::new(&huge_stream_hdr[..]),
            &RawLoadOptions::streaming_default(),
        );
        assert!(matches!(pts_cap_err, Err(RawError::LimitExceeded(_))));

        // Zero variables -> RawParse
        let zero_vars = b"Title: x\nPlotname: tran\nFlags: real\nNo. Variables: 0\nNo. Points: 1\nVariables:\nBinary:\n";
        let zero_err = parse_raw_reader(
            Cursor::new(&zero_vars[..]),
            &RawLoadOptions::streaming_default(),
        );
        assert!(matches!(zero_err, Err(RawError::Parse(_))));
        Ok(())
    }
}
