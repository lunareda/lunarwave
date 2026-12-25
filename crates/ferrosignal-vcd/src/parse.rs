// SPDX-License-Identifier: GPL-3.0-or-later
//! The VCD grammar: header keywords up to `$enddefinitions`, then times and value changes.

use std::collections::HashMap;

use ferrosignal::WaveformDataset;
use ferrosignal::model::dump::{DumpBuilder, DumpSignal, DumpVarKind, tidy_var_name};

use crate::tokens::{Token, Tokens};
use crate::{MAX_VCD_BYTES, VcdError};

/// The name the plot of a VCD file carries.
const PLOT_NAME: &str = "Value change dump";

/// Where the values of one identifier code go.
#[derive(Debug, Clone, Copy)]
enum Target {
    Signal(DumpSignal),
    /// A variable kind that is not drawn, such as a string.
    Skip,
}

fn parse_err(line: usize, message: impl Into<String>) -> VcdError {
    VcdError::Parse {
        line,
        message: message.into(),
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

struct Reader<'a> {
    tokens: Tokens<'a>,
}

impl<'a> Reader<'a> {
    fn next(&mut self) -> Option<Token<'a>> {
        self.tokens.next()
    }

    /// The words up to the next `$end`, which is consumed.
    fn until_end(&mut self, keyword: &str, line: usize) -> Result<Vec<Token<'a>>, VcdError> {
        let mut words = Vec::new();
        loop {
            match self.next() {
                Some(tok) if tok.text == b"$end" => return Ok(words),
                Some(tok) => {
                    if words.len() >= 4096 {
                        return Err(VcdError::LimitExceeded("length of a header section"));
                    }
                    words.push(tok);
                }
                None => {
                    return Err(parse_err(
                        line,
                        format!("the file ends before {keyword} has its $end"),
                    ));
                }
            }
        }
    }
}

fn joined(words: &[Token<'_>]) -> String {
    words
        .iter()
        .map(|w| text(w.text))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Seconds in one tick of `$timescale` (`1ns`, `10 ps`, `100us`).
fn timescale(words: &[Token<'_>], line: usize) -> Result<f64, VcdError> {
    let spec: String = words.iter().map(|w| text(w.text)).collect();
    let digits = spec.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let unit = spec.get(digits.len()..).unwrap_or("");
    let number: f64 = match digits {
        "" | "1" => 1.0,
        "10" => 10.0,
        "100" => 100.0,
        _ => return Err(parse_err(line, format!("`{spec}` is not a timescale"))),
    };
    let unit_seconds = match unit {
        "s" => 1.0,
        "ms" => 1e-3,
        "us" => 1e-6,
        "ns" => 1e-9,
        "ps" => 1e-12,
        "fs" => 1e-15,
        _ => return Err(parse_err(line, format!("`{spec}` is not a timescale"))),
    };
    Ok(number * unit_seconds)
}

/// Read a whole VCD file held in memory into a dataset of one plot.
pub fn parse_vcd_bytes(bytes: &[u8]) -> Result<WaveformDataset, VcdError> {
    if bytes.len() > MAX_VCD_BYTES {
        return Err(VcdError::LimitExceeded("the VCD file is too large"));
    }
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Err(parse_err(1, "the file is empty"));
    }
    let mut reader = Reader {
        tokens: Tokens::new(bytes),
    };
    let mut date = String::new();
    let mut version = String::new();
    let mut seconds_per_tick = 1e-9;
    // Variables arrive before the timescale in some files, so they wait for it.
    let mut pending: Vec<Pending> = Vec::new();
    let mut depth = 0usize;

    loop {
        let Some(tok) = reader.next() else {
            return Err(parse_err(
                reader.tokens.line(),
                "the file ends before $enddefinitions",
            ));
        };
        let line = tok.line;
        match tok.text {
            b"$enddefinitions" => {
                reader.until_end("$enddefinitions", line)?;
                break;
            }
            b"$date" => date = joined(&reader.until_end("$date", line)?),
            b"$version" => version = joined(&reader.until_end("$version", line)?),
            b"$timescale" => {
                seconds_per_tick = timescale(&reader.until_end("$timescale", line)?, line)?;
            }
            b"$scope" => {
                let words = reader.until_end("$scope", line)?;
                let name = words.get(1).or(words.first()).map(|w| text(w.text));
                pending.push(Pending::Scope(name.unwrap_or_default()));
                depth += 1;
            }
            b"$upscope" => {
                reader.until_end("$upscope", line)?;
                if depth == 0 {
                    return Err(parse_err(line, "$upscope without a $scope"));
                }
                depth -= 1;
                pending.push(Pending::Up);
            }
            b"$var" => {
                let words = reader.until_end("$var", line)?;
                pending.push(Pending::Var(var_decl(&words, line)?));
            }
            other if other.starts_with(b"$") => {
                // $comment, $timezero and keywords other tools add carry nothing drawn.
                reader.until_end(&text(other), line)?;
            }
            other => {
                return Err(parse_err(
                    line,
                    format!("`{}` is not a VCD header keyword", text(other)),
                ));
            }
        }
    }

    let mut dump = DumpBuilder::new(seconds_per_tick).map_err(|e| VcdError::at(1, e))?;
    let mut ids: HashMap<&[u8], Target> = HashMap::new();
    for item in pending {
        match item {
            Pending::Scope(name) => dump.push_scope(&name).map_err(|e| VcdError::at(0, e))?,
            Pending::Up => dump.pop_scope(),
            Pending::Var(var) => {
                let target = match (ids.get(var.id), var.kind) {
                    (Some(Target::Signal(signal)), _) => {
                        dump.add_alias(*signal, &var.name)
                            .map_err(|e| VcdError::at(var.line, e))?;
                        continue;
                    }
                    (Some(Target::Skip), _) | (None, None) => Target::Skip,
                    (None, Some(kind)) => Target::Signal(
                        dump.add_signal(&var.name, kind)
                            .map_err(|e| VcdError::at(var.line, e))?,
                    ),
                };
                ids.insert(var.id, target);
            }
        }
    }
    if dump.is_empty() {
        return Err(parse_err(1, "the file declares no variables"));
    }

    read_values(&mut reader, &mut dump, &ids)?;
    let plot = dump
        .finish(PLOT_NAME, &version, &date)
        .map_err(|e| VcdError::at(reader.tokens.line(), e))?;
    let mut dataset = WaveformDataset::new();
    dataset
        .push_plot(plot)
        .map_err(|e| VcdError::at(reader.tokens.line(), e))?;
    Ok(dataset)
}

enum Pending<'a> {
    Scope(String),
    Up,
    Var(VarDecl<'a>),
}

struct VarDecl<'a> {
    id: &'a [u8],
    name: String,
    /// `None` for a kind that is not drawn.
    kind: Option<DumpVarKind>,
    line: usize,
}

/// `$var <type> <size> <id> <name> [range] $end`.
fn var_decl<'a>(words: &[Token<'a>], line: usize) -> Result<VarDecl<'a>, VcdError> {
    let (Some(kind), Some(size), Some(id), Some(_)) =
        (words.first(), words.get(1), words.get(2), words.get(3))
    else {
        return Err(parse_err(line, "a $var needs a type, size, code and name"));
    };
    let width: usize = std::str::from_utf8(size.text)
        .ok()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| {
            parse_err(
                line,
                format!("`{}` is not a variable size", text(size.text)),
            )
        })?;
    let raw_name = words.get(3..).map(joined).unwrap_or_default();
    let kind = match kind.text {
        b"real" | b"realtime" | b"real_parameter" | b"shortreal" => Some(DumpVarKind::Real),
        b"string" => None,
        b"event" => Some(DumpVarKind::Logic { width: 1 }),
        _ => Some(DumpVarKind::Logic {
            width: width.max(1),
        }),
    };
    Ok(VarDecl {
        id: id.text,
        name: tidy_var_name(&raw_name, width),
        kind,
        line,
    })
}

fn lookup(ids: &HashMap<&[u8], Target>, id: &[u8], line: usize) -> Result<Target, VcdError> {
    ids.get(id).copied().ok_or_else(|| {
        parse_err(
            line,
            format!("`{}` is not a declared variable code", text(id)),
        )
    })
}

/// The value section: `#time`, scalar changes `1!`, vectors `b0101 !`, reals `r1.5 !`.
fn read_values(
    reader: &mut Reader<'_>,
    dump: &mut DumpBuilder,
    ids: &HashMap<&[u8], Target>,
) -> Result<(), VcdError> {
    while let Some(tok) = reader.next() {
        let line = tok.line;
        let at = |e| VcdError::at(line, e);
        let Some((&first, rest)) = tok.text.split_first() else {
            continue;
        };
        match first {
            b'#' => {
                let tick: u64 = std::str::from_utf8(rest)
                    .ok()
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| {
                        parse_err(line, format!("`{}` is not a time", text(tok.text)))
                    })?;
                dump.set_time(tick)
                    .map_err(|_| parse_err(line, "time goes backwards"))?;
            }
            b'$' => match tok.text {
                b"$dumpoff" => dump.all_unknown().map_err(at)?,
                b"$comment" => {
                    reader.until_end("$comment", line)?;
                }
                // $dumpvars, $dumpall, $dumpon and $end wrap value changes read as usual.
                _ => {}
            },
            b'b' | b'B' | b'r' | b'R' | b's' | b'S' => {
                let Some(id) = reader.next() else {
                    return Err(parse_err(
                        line,
                        "the file ends in the middle of a value change",
                    ));
                };
                let signal = match lookup(ids, id.text, id.line)? {
                    Target::Signal(signal) => signal,
                    Target::Skip => continue,
                };
                match first {
                    b'b' | b'B' => dump.change_text(signal, rest).map_err(at)?,
                    b'r' | b'R' => {
                        let value: f64 = std::str::from_utf8(rest)
                            .ok()
                            .and_then(|s| s.parse().ok())
                            .ok_or_else(|| {
                                parse_err(line, format!("`{}` is not a number", text(rest)))
                            })?;
                        dump.change_real(signal, value).map_err(at)?;
                    }
                    // A string value on a drawn variable is not drawn.
                    _ => {}
                }
            }
            b'0' | b'1' | b'x' | b'X' | b'z' | b'Z' | b'u' | b'U' | b'w' | b'W' | b'l' | b'L'
            | b'h' | b'H' | b'-' => {
                if rest.is_empty() {
                    return Err(parse_err(
                        line,
                        "the file ends in the middle of a value change",
                    ));
                }
                if let Target::Signal(signal) = lookup(ids, rest, line)? {
                    dump.change_text(signal, &[first]).map_err(at)?;
                }
            }
            _ => {
                return Err(parse_err(
                    line,
                    format!("`{}` is not a value change", text(tok.text)),
                ));
            }
        }
    }
    Ok(())
}
