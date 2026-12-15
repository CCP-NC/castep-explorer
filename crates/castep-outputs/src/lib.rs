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

use parsers::bands::{parse_bands_bytes, BandsData};
use parsers::castep::{parse_castep_bytes, CastepRun};
use parsers::cell_param::{parse_cell_bytes, parse_param_bytes, CellData, ParamData};
use parsers::err::{parse_err_bytes, ErrData};
use parsers::md_geom::{parse_md_geom_bytes, MdGeomFrame};
use parsers::phonon::{parse_phonon_bytes, PhononData};
use parsers::phonon_dos::{parse_phonon_dos_bytes, PhononDosData};

/// The result of [`parse_auto_bytes`], tagged by format.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
#[serde(tag = "format", content = "data", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
pub enum ParsedFile {
    Bands(BandsData),
    Castep(Vec<CastepRun>),
    Cell(CellData),
    Param(ParamData),
    Geom(Vec<MdGeomFrame>),
    Md(Vec<MdGeomFrame>),
    Phonon(PhononData),
    PhononDos(PhononDosData),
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
    Ok(match format {
        FileFormat::Bands => parse_bands_bytes(input, options)?.map(ParsedFile::Bands),
        FileFormat::Castep => parse_castep_bytes(input, options)?.map(ParsedFile::Castep),
        FileFormat::Cell => parse_cell_bytes(input, options)?.map(ParsedFile::Cell),
        FileFormat::Param => parse_param_bytes(input, options)?.map(ParsedFile::Param),
        FileFormat::Geom => parse_md_geom_bytes(input, options)?.map(ParsedFile::Geom),
        FileFormat::Md => parse_md_geom_bytes(input, options)?.map(ParsedFile::Md),
        FileFormat::Phonon => parse_phonon_bytes(input, options)?.map(ParsedFile::Phonon),
        FileFormat::PhononDos => parse_phonon_dos_bytes(input, options)?.map(ParsedFile::PhononDos),
        FileFormat::Err => parse_err_bytes(input, options)?.map(ParsedFile::Err),
        other => return Err(ParseError::UnsupportedFormat(other.extension().to_owned())),
    })
}
