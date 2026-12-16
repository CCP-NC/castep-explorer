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

use bin_parsers::cst_esp::{parse_cst_esp_bytes, CstEspData};
use bin_parsers::epme_bin::{parse_epme_bin_bytes, EpmeBinData};
use bin_parsers::pdos_bin::{parse_pdos_bin_bytes, PdosBinData};
use parsers::bands::{parse_bands_bytes, BandsData};
use parsers::castep::{parse_castep_bytes, CastepRun};
use parsers::cell_param::{parse_cell_bytes, parse_param_bytes, CellData, ParamData};
use parsers::efield::{parse_efield_bytes, EfieldData};
use parsers::elastic::{parse_elastic_bytes, ElasticData};
use parsers::epme::{parse_epme_bytes, EpmeData};
use parsers::err::{parse_err_bytes, ErrData};
use parsers::fmt_grid::{
    parse_chdiff_fmt_bytes, parse_den_fmt_bytes, parse_elf_fmt_bytes, parse_pot_fmt_bytes, GridData,
};
use parsers::hug::{parse_hug_bytes, HugData};
use parsers::magres::{parse_magres_bytes, MagresData};
use parsers::md_geom::{parse_md_geom_bytes, MdGeomFrame};
use parsers::phonon::{parse_phonon_bytes, PhononData};
use parsers::phonon_dos::{parse_phonon_dos_bytes, PhononDosData};
use parsers::tddft::{parse_tddft_bytes, TddftData};
use parsers::ts::{parse_ts_bytes, TsData};
use parsers::xrd_sf::{parse_xrd_sf_bytes, XrdSfData};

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
    Magres(MagresData),
    Elastic(ElasticData),
    Efield(EfieldData),
    Tddft(TddftData),
    Ts(TsData),
    Hug(HugData),
    XrdSf(XrdSfData),
    Epme(EpmeData),
    DenFmt(GridData),
    PotFmt(GridData),
    ElfFmt(GridData),
    ChdiffFmt(GridData),
    CstEsp(CstEspData),
    EpmeBin(EpmeBinData),
    PdosBin(PdosBinData),
}

impl ParsedFile {
    /// The volumetric grid payload, for the four `*_fmt` formats.
    pub fn grid_mut(&mut self) -> Option<&mut GridData> {
        match self {
            ParsedFile::DenFmt(g)
            | ParsedFile::PotFmt(g)
            | ParsedFile::ElfFmt(g)
            | ParsedFile::ChdiffFmt(g) => Some(g),
            _ => None,
        }
    }

    /// The orbital projection payload, for `.pdos_bin`.
    pub fn pdos_bin_mut(&mut self) -> Option<&mut PdosBinData> {
        match self {
            ParsedFile::PdosBin(p) => Some(p),
            _ => None,
        }
    }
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
        FileFormat::Magres => parse_magres_bytes(input, options)?.map(ParsedFile::Magres),
        FileFormat::Elastic => parse_elastic_bytes(input, options)?.map(ParsedFile::Elastic),
        FileFormat::Efield => parse_efield_bytes(input, options)?.map(ParsedFile::Efield),
        FileFormat::Tddft => parse_tddft_bytes(input, options)?.map(ParsedFile::Tddft),
        FileFormat::Ts => parse_ts_bytes(input, options)?.map(ParsedFile::Ts),
        FileFormat::Hug => parse_hug_bytes(input, options)?.map(ParsedFile::Hug),
        FileFormat::XrdSf => parse_xrd_sf_bytes(input, options)?.map(ParsedFile::XrdSf),
        FileFormat::Epme => parse_epme_bytes(input, options)?.map(ParsedFile::Epme),
        FileFormat::DenFmt => parse_den_fmt_bytes(input, options)?.map(ParsedFile::DenFmt),
        FileFormat::PotFmt => parse_pot_fmt_bytes(input, options)?.map(ParsedFile::PotFmt),
        FileFormat::ElfFmt => parse_elf_fmt_bytes(input, options)?.map(ParsedFile::ElfFmt),
        FileFormat::ChdiffFmt => parse_chdiff_fmt_bytes(input, options)?.map(ParsedFile::ChdiffFmt),
        FileFormat::CstEsp => parse_cst_esp_bytes(input, options)?.map(ParsedFile::CstEsp),
        FileFormat::EpmeBin => parse_epme_bin_bytes(input, options)?.map(ParsedFile::EpmeBin),
        FileFormat::PdosBin => parse_pdos_bin_bytes(input, options)?.map(ParsedFile::PdosBin),
    })
}
