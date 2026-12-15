//! Parsers for CASTEP output files.
//!
//! A Rust port of [`castep_outputs`](https://github.com/oerc0122/castep_outputs)
//! by Jacob Wilkins (BSD-3-Clause). The crate is IO-agnostic: every parser
//! works on a [`std::io::BufRead`] (text) or [`std::io::Read`] (binary), plus
//! `_str` / `_bytes` conveniences.
//!
//! Parsers never panic on malformed input. They return
//! [`ParseOutput`] carrying [`Diagnostic`]s for recoverable problems and a
//! [`ParseError`] when nothing useful can be extracted.

pub mod bin_parsers;
pub mod error;
pub mod format;
pub mod num;
pub mod parsers;
pub mod reader;
pub mod types;

pub use error::{Diagnostic, ParseError, ParseOptions, ParseOutput, Severity};
pub use format::FileFormat;
pub use parsers::castep::CastepFilters;
pub use reader::LineReader;
pub use types::*;

use serde::{Deserialize, Serialize};

use parsers::err::{parse_err_bytes, ErrData};

/// The result of [`parse_auto_bytes`], tagged by format.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
#[serde(tag = "format", content = "data", rename_all = "snake_case")]
pub enum ParsedFile {
    Err(ErrData),
}

/// Detect the format from `filename` and parse `input` accordingly.
pub fn parse_auto_bytes(
    filename: &str,
    input: &[u8],
    options: &ParseOptions,
) -> Result<ParseOutput<ParsedFile>, ParseError> {
    let format = FileFormat::from_filename(filename)
        .ok_or_else(|| ParseError::UnsupportedFormat(filename.to_owned()))?;
    parse_format_bytes(format, input, options)
}

/// Parse `input` as an explicitly chosen format.
pub fn parse_format_bytes(
    format: FileFormat,
    input: &[u8],
    options: &ParseOptions,
) -> Result<ParseOutput<ParsedFile>, ParseError> {
    match format {
        FileFormat::Err => Ok(parse_err_bytes(input, options)?.map(ParsedFile::Err)),
        other => Err(ParseError::UnsupportedFormat(other.extension().to_owned())),
    }
}
