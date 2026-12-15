//! `.castep` output parser.
//!
//! Layout: [`mod@header`] (build info, run bookkeeping, options), [`cell`] (cell, species,
//! pseudopotentials, k-points, symmetry), [`scf`] (SCF cycles, energies, dipole),
//! [`geom_md`] (forces, stresses, geometry optimisation, MD), [`properties`]
//! (populations, NMR, elastic, polarisation) and [`spectra`] (phonons, optics, TDDFT,
//! band structure, thermodynamics). Each module owns a `*Sections` struct that is
//! flattened into [`CastepRun`], and a `handle` method that recognises its sections.

pub mod block;
pub mod cell;
pub mod external;
pub mod geom_md;
pub mod header;
pub mod properties;
pub mod scf;
pub mod spectra;
pub mod util;

use std::io::BufRead;

use bitflags::bitflags;
use serde::{Deserialize, Serialize};

use crate::error::{ParseError, ParseOptions, ParseOutput};
use crate::reader::LineReader;

bitflags! {
    /// Which sections of a `.castep` file to extract.
    ///
    /// Mirrors the upstream `Filters` flag enum; presets are `LOW`, `MEDIUM`,
    /// `HIGH` (the default), `FULL` and `TESTING`.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct CastepFilters: u32 {
        const BS = 1 << 0;
        const CELL = 1 << 1;
        const CHEM_SHIELDING = 1 << 2;
        const DELTA_SCF = 1 << 3;
        const DIPOLE = 1 << 4;
        const ELASTIC = 1 << 5;
        const ELF = 1 << 6;
        const FINAL_CONFIG = 1 << 7;
        const FORCE = 1 << 8;
        const GEOM_OPT = 1 << 9;
        const MD = 1 << 10;
        const MD_SUMMARY = 1 << 11;
        const OPTICS = 1 << 12;
        const PARAMETERS = 1 << 13;
        const PHONON = 1 << 14;
        const POLARISATION = 1 << 15;
        const POPN_ANALYSIS = 1 << 16;
        const POSITION = 1 << 17;
        const PSPOT = 1 << 18;
        const SCF = 1 << 19;
        const SOLVATION = 1 << 20;
        const SPECIES_PROPS = 1 << 21;
        const SPIN = 1 << 22;
        const STRESS = 1 << 23;
        const SYMMETRIES = 1 << 24;
        const SYS_INFO = 1 << 25;
        const TDDFT = 1 << 26;
        const TEST_EXTRA_DATA = 1 << 27;
        const THERMODYNAMICS = 1 << 28;
        const TSS = 1 << 29;

        const LOW = Self::BS.bits() | Self::CELL.bits() | Self::CHEM_SHIELDING.bits()
            | Self::DIPOLE.bits() | Self::ELASTIC.bits() | Self::ELF.bits()
            | Self::FINAL_CONFIG.bits() | Self::FORCE.bits() | Self::MD_SUMMARY.bits()
            | Self::OPTICS.bits() | Self::POPN_ANALYSIS.bits() | Self::POSITION.bits()
            | Self::POLARISATION.bits() | Self::SOLVATION.bits() | Self::SPECIES_PROPS.bits()
            | Self::SPIN.bits() | Self::STRESS.bits() | Self::TDDFT.bits()
            | Self::THERMODYNAMICS.bits() | Self::TSS.bits() | Self::DELTA_SCF.bits();
        const MEDIUM = Self::LOW.bits() | Self::PARAMETERS.bits() | Self::GEOM_OPT.bits()
            | Self::MD.bits() | Self::PHONON.bits();
        const HIGH = Self::MEDIUM.bits() | Self::PSPOT.bits() | Self::SYMMETRIES.bits()
            | Self::SYS_INFO.bits();
        const FULL = Self::HIGH.bits() | Self::SCF.bits();
        const ALL = Self::FULL.bits();
        const TESTING = Self::BS.bits() | Self::CELL.bits() | Self::CHEM_SHIELDING.bits()
            | Self::DIPOLE.bits() | Self::ELASTIC.bits() | Self::ELF.bits() | Self::FORCE.bits()
            | Self::GEOM_OPT.bits() | Self::MD.bits() | Self::OPTICS.bits()
            | Self::PHONON.bits() | Self::POPN_ANALYSIS.bits() | Self::POSITION.bits()
            | Self::PSPOT.bits() | Self::SOLVATION.bits() | Self::SPECIES_PROPS.bits()
            | Self::STRESS.bits() | Self::TDDFT.bits() | Self::TEST_EXTRA_DATA.bits()
            | Self::THERMODYNAMICS.bits() | Self::TSS.bits();
    }
}

impl Default for CastepFilters {
    fn default() -> Self {
        CastepFilters::HIGH
    }
}

impl serde::Serialize for CastepFilters {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u32(self.bits())
    }
}

/// Accepts either the raw bit pattern or a `"CELL | POSITION"` style string
/// (any flag or preset name, case-insensitive, `|`/`,`/`+`/space separated).
impl<'de> serde::Deserialize<'de> for CastepFilters {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl serde::de::Visitor<'_> for V {
            type Value = CastepFilters;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a CastepFilters bit pattern or flag-name string")
            }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Self::Value, E> {
                u32::try_from(v)
                    .ok()
                    .and_then(CastepFilters::from_bits)
                    .ok_or_else(|| E::custom("invalid CastepFilters bits"))
            }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<Self::Value, E> {
                u64::try_from(v)
                    .map_err(|_| E::custom("invalid CastepFilters bits"))
                    .and_then(|v| self.visit_u64(v))
            }
            fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<Self::Value, E> {
                if v >= 0.0 && v.fract() == 0.0 && v <= f64::from(u32::MAX) {
                    self.visit_u64(v as u64)
                } else {
                    Err(E::custom("invalid CastepFilters bits"))
                }
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Self::Value, E> {
                CastepFilters::from_names(v)
                    .ok_or_else(|| E::custom(format!("unknown CastepFilters name in {v:?}")))
            }
        }
        d.deserialize_any(V)
    }
}

impl CastepFilters {
    /// Parse `"CELL | POSITION"`, `"high"`, `"low,spin"`, ... into a flag set.
    pub fn from_names(s: &str) -> Option<Self> {
        let mut out = CastepFilters::empty();
        for name in s
            .split(|c: char| matches!(c, '|' | ',' | '+') || c.is_whitespace())
            .filter(|n| !n.is_empty())
        {
            if name.eq_ignore_ascii_case("NONE") {
                continue;
            }
            let flag = CastepFilters::from_name(&name.to_ascii_uppercase())?;
            out |= flag;
        }
        Some(out)
    }
}

/// Shared, read-only context for section handlers.
#[derive(Debug, Clone, Copy)]
pub struct Ctx {
    pub filters: CastepFilters,
}

impl Ctx {
    /// Is any of `f` requested?
    pub fn wants(&self, f: CastepFilters) -> bool {
        self.filters.intersects(f)
    }
}

/// One calculation found in a `.castep` file (a file may hold several: continuations,
/// restarts, ...). Fields are grouped by the module that parses them; the groups are
/// flattened so the JSON stays flat, matching upstream.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct CastepRun {
    #[serde(flatten)]
    pub header: header::HeaderSections,
    #[serde(flatten)]
    pub cell: cell::CellSections,
    #[serde(flatten)]
    pub scf: scf::ScfSections,
    #[serde(flatten)]
    pub geom_md: geom_md::GeomMdSections,
    #[serde(flatten)]
    pub properties: properties::PropertySections,
    #[serde(flatten)]
    pub spectra: spectra::SpectraSections,
    #[serde(flatten)]
    pub external: external::ExternalSections,
}

pub fn parse_castep_reader<R: BufRead>(
    reader: R,
    options: &ParseOptions,
) -> Result<ParseOutput<Vec<CastepRun>>, ParseError> {
    let ctx = Ctx {
        filters: options.filters.unwrap_or_default(),
    };
    let mut r = LineReader::new(reader);
    let mut runs: Vec<CastepRun> = Vec::new();
    let mut run = CastepRun::default();
    let mut line = String::new();

    while let Some(l) = r.next_line()? {
        line.clear();
        line.push_str(l);
        if header::starts_run(&line) && run != CastepRun::default() {
            runs.push(std::mem::take(&mut run));
        }
        let _consumed = run.header.handle(&line, &mut r, &ctx)?
            || run.cell.handle(&line, &mut r, &ctx)?
            || run.scf.handle(&line, &mut r, &ctx)?
            || run.geom_md.handle(&line, &mut r, &ctx)?
            || run.properties.handle(&line, &mut r, &ctx)?
            || run.spectra.handle(&line, &mut r, &ctx)?
            || run.external.handle(&line, &mut r, &ctx)?;
        if let Some(mem) = run.geom_md.memory_estimate_override.take() {
            run.header.memory_estimate = mem;
        }
        run.geom_md.take_snapshot_inputs(&mut run.scf, &run.cell);
    }
    if run != CastepRun::default() {
        runs.push(run);
    }
    let warnings = r.take_warnings();
    ParseOutput::finish(runs, warnings, options)
}

super::text_entry_points!(
    parse_castep_reader,
    parse_castep_str,
    parse_castep_bytes,
    Vec<CastepRun>
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_nest() {
        assert!(CastepFilters::HIGH.contains(CastepFilters::MEDIUM));
        assert!(CastepFilters::MEDIUM.contains(CastepFilters::LOW));
        assert!(!CastepFilters::HIGH.contains(CastepFilters::SCF));
        assert!(CastepFilters::FULL.contains(CastepFilters::SCF));
    }

    #[test]
    fn names_parse() {
        assert_eq!(
            CastepFilters::from_names("cell | Position"),
            Some(CastepFilters::CELL | CastepFilters::POSITION)
        );
        assert_eq!(CastepFilters::from_names("HIGH"), Some(CastepFilters::HIGH));
        assert_eq!(CastepFilters::from_names("bogus"), None);
    }
}
