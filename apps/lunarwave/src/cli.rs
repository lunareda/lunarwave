// SPDX-License-Identifier: GPL-3.0-or-later
//! The command line: open files in the window, or draw and describe them without one.

use std::path::PathBuf;

use crate::render::{DEFAULT_SIZE, RenderRequest};
use crate::settings::AppTheme;

/// Largest picture `render` draws, per side.
pub const MAX_RENDER_SIDE: u32 = 8192;

/// What the command line asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum Cli {
    /// Open the window with these files, each in its own tab.
    Open(Vec<PathBuf>),
    Render(RenderRequest),
    Info(PathBuf),
    Help,
    Version,
}

pub const USAGE: &str = "\
LunarWave: a viewer for circuit simulation waveforms.

Usage:
  lunarwave [FILE...]           Open the files in the window, one tab each
  lunarwave render FILE [options]
                                Draw a plot to an SVG, PNG or CSV file without a window
  lunarwave info FILE           List the plots and signals in a file
  lunarwave --help | --version

Render options:
  -o, --output PATH             Output file; .svg, .png or .csv (default: FILE with .svg)
  -s, --signal NAME             A signal or expression to draw; repeat for more
                                (default: the first voltages, as the window shows)
      --stack                   One pane per signal instead of one shared pane
      --plot NAME|INDEX         Which plot of the file (default: the first with data)
      --size WxH                Picture size in pixels (default: 1280x720)
      --theme NAME              dark, high-contrast-dark, warm-dark, light, warm-light, paper

Files: SPICE results in .raw form, text or binary, VCD value change dumps and FST files.
";

/// Read the arguments after the program name.
pub fn parse(args: &[String]) -> Result<Cli, String> {
    let Some(first) = args.first() else {
        return Ok(Cli::Open(Vec::new()));
    };
    let rest = args.get(1..).unwrap_or_default();
    match first.as_str() {
        "render" | "info" if rest.iter().any(|a| a == "-h" || a == "--help") => Ok(Cli::Help),
        "-h" | "--help" | "help" => Ok(Cli::Help),
        "-V" | "--version" | "version" => Ok(Cli::Version),
        "render" => parse_render(rest).map(Cli::Render),
        "info" => match rest {
            [file] => Ok(Cli::Info(PathBuf::from(file))),
            _ => Err("`info` takes one file.".to_owned()),
        },
        _ => {
            let mut files = Vec::new();
            for arg in args {
                if arg.starts_with('-') && arg != "-" {
                    return Err(format!("Unknown option `{arg}`."));
                }
                files.push(PathBuf::from(arg));
            }
            Ok(Cli::Open(files))
        }
    }
}

fn parse_render(args: &[String]) -> Result<RenderRequest, String> {
    let mut input = None;
    let mut req = RenderRequest {
        input: PathBuf::new(),
        output: None,
        signals: Vec::new(),
        stack: false,
        plot: None,
        size: DEFAULT_SIZE,
        theme: AppTheme::default(),
    };
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = |name: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| format!("`{name}` needs a value."))
        };
        match arg.as_str() {
            "-o" | "--output" => req.output = Some(PathBuf::from(value(arg)?)),
            "-s" | "--signal" => req.signals.push(value(arg)?),
            "--stack" => req.stack = true,
            "--plot" => req.plot = Some(value(arg)?),
            "--size" => req.size = parse_size(&value(arg)?)?,
            "--theme" => {
                let name = value(arg)?;
                req.theme = AppTheme::from_slug(&name)
                    .ok_or_else(|| format!("Unknown theme `{name}`. {}", theme_list()))?;
            }
            other if other.starts_with('-') => return Err(format!("Unknown option `{other}`.")),
            other => {
                if input.replace(PathBuf::from(other)).is_some() {
                    return Err("`render` takes one input file.".to_owned());
                }
            }
        }
    }
    req.input = input.ok_or_else(|| "`render` needs an input file.".to_owned())?;
    Ok(req)
}

fn parse_size(text: &str) -> Result<(u32, u32), String> {
    let bad = || format!("Size `{text}` should look like 1280x720.");
    let (w, h) = text.split_once(['x', 'X']).ok_or_else(bad)?;
    let w: u32 = w.trim().parse().map_err(|_| bad())?;
    let h: u32 = h.trim().parse().map_err(|_| bad())?;
    if !(64..=MAX_RENDER_SIDE).contains(&w) || !(64..=MAX_RENDER_SIDE).contains(&h) {
        return Err(format!(
            "Size `{text}` is out of range: each side from 64 to {MAX_RENDER_SIDE} pixels."
        ));
    }
    Ok((w, h))
}

fn theme_list() -> String {
    let names: Vec<&str> = AppTheme::ALL.iter().map(|t| t.slug()).collect();
    format!("Themes: {}", names.join(", "))
}
