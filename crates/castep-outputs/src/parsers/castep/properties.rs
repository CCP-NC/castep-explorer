//! Population analysis, response-property tensors, elastic data and Berry-phase
//! polarisation sections of `.castep` files.

use std::collections::BTreeMap;
use std::io::BufRead;

use serde::{Deserialize, Serialize};

use super::block::{Block, Cursor};
use super::util::{floats_in, is_border, normalise_key, numbers_in};
use super::{CastepFilters, Ctx};
use crate::error::ParseError;
use crate::num::{all_floats, parse_f64};
use crate::reader::LineReader;
use crate::types::{AtomEntry, AtomIndex, SixVector, ThreeByThreeMatrix, ThreeVector};

pub type SixBySixMatrix = [[f64; 6]; 6];

const MAGRES_TASKS: [&str; 5] = [
    "Chemical Shielding",
    "Chemical Shielding and Electric Field Gradient",
    "Electric Field Gradient",
    "(An)Isotropic J-coupling",
    "Hyperfine",
];

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct PropertySections {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mulliken_popn: Option<Vec<AtomEntry<MullikenInfo>>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub born: Vec<Vec<AtomEntry<ThreeByThreeMatrix>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orbital_popn: Option<OrbitalPopulations>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bonds: Option<Vec<BondEntry>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hirshfeld: Option<Vec<AtomEntry<f64>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elf: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub magres: Vec<MagresBlock>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elastic: Option<ElasticSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub berry_phase: Option<BerryPhase>,
}

/// Mulliken population of one atom. Spin-separated runs fill the `up_*`/`dn_*` fields
/// instead of `s`..`f`; `total` is then `up_total + dn_total`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct MullikenInfo {
    pub spin_sep: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub s: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub d: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub f: Option<f64>,
    pub total: f64,
    pub charge: f64,
    pub spin: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up_s: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up_p: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up_d: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up_f: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up_total: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dn_s: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dn_p: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dn_d: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dn_f: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dn_total: Option<f64>,
}

/// Orbital populations. `atoms` holds the per-orbital charges of each atom
/// (upstream keyed each atom by `(species, index)` with orbital labels such as `S`, `Px`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct OrbitalPopulations {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub atoms: Vec<AtomEntry<BTreeMap<String, f64>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_projected: Option<Vec<f64>>,
}

/// One bond of the final bonding report. Spin is absent when not printed or zero.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct BondEntry {
    pub atom_1: AtomIndex,
    pub atom_2: AtomIndex,
    pub population: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spin: Option<f64>,
    pub length: f64,
}

/// One magnetic-resonance table. `task` is the table name, `atoms` one entry per nucleus.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct MagresBlock {
    pub task: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub atoms: Vec<AtomEntry<MagresValues>>,
}

/// Values of one nucleus in a magres table. Only the columns of that table are set.
/// `asym` is `Some(None)` when CASTEP prints `N/A`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct MagresValues {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cs_iso: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cs_aniso: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asym: Option<Option<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cq: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eta: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fermi_contact: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spin_dipolar: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paramagnetic: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diamagnetic: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hf_iso: Option<f64>,
}

/// Elastic data. `contributions` maps each `"<name> Contribution"` label to its 6x6 matrix.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct ElasticSection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elastic_constants: Option<SixBySixMatrix>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compliance_matrix: Option<SixBySixMatrix>,
    #[serde(flatten)]
    pub contributions: BTreeMap<String, SixBySixMatrix>,
    #[serde(flatten)]
    pub properties: ElasticProperties,
}

/// The "Elastic Properties" table. Unknown rows are dropped with an info diagnostic.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct ElasticProperties {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub young_s_modulus: Option<ThreeVector>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poisson_ratios: Option<SixVector>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bulk_modulus: Option<ThreeVector>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shear_modulus: Option<ThreeVector>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed_of_sound: Option<ThreeByThreeMatrix>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub longitudinal_waves: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transverse_waves: Option<f64>,
}

/// Berry-phase polarisation. Fields are replaced by whichever table provides them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct BerryPhase {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elec: Option<PolarisationVector>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ionic: Option<PolarisationVector>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<PolarisationVector>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ionic_contribution_to_polarisation: Option<IonicContribution>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub polarisation: Option<Polarisation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume_polarisation: Option<VolumePolarisation>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct PolarisationVector {
    pub units: String,
    pub val: ThreeVector,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct IonicContribution {
    pub units: String,
    pub total: ThreeVector,
    pub ions: Vec<IonContribution>,
}

/// One ion of the ionic contribution table. `species` and `ion` are the 1-based
/// species and ion numbers printed by CASTEP.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct IonContribution {
    pub species: usize,
    pub ion: usize,
    pub coords: ThreeVector,
    pub polarisation: ThreeVector,
}

/// The `polarisation` entry: either a phase/value table (keyed by the CASTEP row label)
/// or the quantum table (one row per direction).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct Polarisation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub units: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub val: Option<BTreeMap<String, Vec<f64>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<BTreeMap<String, Vec<f64>>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub directions: Vec<PolarisationDirection>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct PolarisationDirection {
    pub direction: ThreeVector,
    pub elec: f64,
    pub ionic: f64,
    pub total: f64,
    pub quantum: f64,
    pub units: String,
}

/// Volume polarisation rows (`Electronic`, `Ionic`, `Total`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct VolumePolarisation {
    pub units: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub electronic: Option<ThreeVector>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ionic: Option<ThreeVector>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<ThreeVector>,
}

impl BerryPhase {
    /// Upstream `dict.update`: every key present in `other` replaces ours.
    fn merge(&mut self, other: BerryPhase) {
        self.elec = other.elec.or(self.elec.take());
        self.ionic = other.ionic.or(self.ionic.take());
        self.total = other.total.or(self.total.take());
        self.ionic_contribution_to_polarisation = other
            .ionic_contribution_to_polarisation
            .or(self.ionic_contribution_to_polarisation.take());
        self.polarisation = other.polarisation.or(self.polarisation.take());
        self.volume_polarisation = other
            .volume_polarisation
            .or(self.volume_polarisation.take());
    }
}

impl PropertySections {
    /// Try to recognise a section starting at `line`; if so consume it (reading
    /// further lines from `r` as needed) and return `Ok(true)`.
    pub(super) fn handle<R: BufRead>(
        &mut self,
        line: &str,
        r: &mut LineReader<R>,
        ctx: &Ctx,
    ) -> Result<bool, ParseError> {
        let popn = ctx.wants(CastepFilters::POPN_ANALYSIS);
        let chem = ctx.wants(CastepFilters::CHEM_SHIELDING);
        let elastic = ctx.wants(CastepFilters::ELASTIC);
        let pol = ctx.wants(CastepFilters::POLARISATION);

        if line.trim() == "Atomic Populations (Mulliken)" {
            if let Some(b) = read_block(r, line, is_eq, 2)?.filter(|_| popn) {
                let mut notes = Notes::default();
                self.mulliken_popn = Some(process_mulliken(&b, &mut notes));
                notes.flush(r);
            }
            return Ok(true);
        }
        if line.trim() == "Born Effective Charges" {
            if let Some(b) = read_block(r, line, is_eq, 1)?.filter(|_| popn) {
                let mut notes = Notes::default();
                self.born.push(process_born(&b, &mut notes));
                notes.flush(r);
            }
            return Ok(true);
        }
        if line.trim() == "Orbital Populations" {
            if let Some(b) = read_block(r, line, is_dash, 3)?.filter(|_| popn) {
                self.orbital_popn = Some(process_orbital(&b));
            }
            return Ok(true);
        }
        if is_bond_header(line) {
            if let Some(b) = read_block(r, line, is_eq, 2)?.filter(|_| popn) {
                let mut notes = Notes::default();
                self.bonds = Some(process_bonds(&b, &mut notes));
                notes.flush(r);
            }
            return Ok(true);
        }
        if line.trim() == "Hirshfeld Analysis" {
            if let Some(b) = read_block(r, line, is_eq, 2)?.filter(|_| popn) {
                self.hirshfeld = Some(process_hirshfeld(&b));
            }
            return Ok(true);
        }
        if line.trim() == "ELF grid sample" {
            if let Some(b) =
                read_block(r, line, is_dash, 2)?.filter(|_| ctx.wants(CastepFilters::ELF))
            {
                self.elf = Some(b.iter().filter_map(elf_value).collect());
            }
            return Ok(true);
        }

        if let Some(task) = magres_task(line) {
            if let Some(b) = read_block(r, line, is_eq, 1)?.filter(|_| chem) {
                self.magres.push(process_magres(&b, task));
            }
            return Ok(true);
        }

        if line.trim() == "Elastic Constants Tensor (GPa)" {
            if let Some(b) = read_block(r, line, is_eq, 1)?.filter(|_| elastic) {
                let mut notes = Notes::default();
                let m = to_matrix::<6>(
                    &matrix_rows(&b, 0),
                    "elastic constants",
                    b.line_no(0),
                    &mut notes,
                );
                self.elastic
                    .get_or_insert_with(Default::default)
                    .elastic_constants = m;
                notes.flush(r);
            }
            return Ok(true);
        }
        if line.trim() == "Compliance Matrix (GPa^-1)" {
            if let Some(b) = read_block(r, line, is_eq, 1)?.filter(|_| elastic) {
                let mut notes = Notes::default();
                let m = to_matrix::<6>(
                    &matrix_rows(&b, 0),
                    "compliance matrix",
                    b.line_no(0),
                    &mut notes,
                );
                self.elastic
                    .get_or_insert_with(Default::default)
                    .compliance_matrix = m;
                notes.flush(r);
            }
            return Ok(true);
        }
        if line.contains("Contribution ::") {
            let Some(b) = read_block(r, line, |l| l.trim().is_empty(), 1)? else {
                return Ok(true);
            };
            let Some(pos) = line.rfind(" Contribution") else {
                r.warn_at(
                    b.line_no(0),
                    "invalid elastic contribution header; section skipped",
                );
                return Ok(true);
            };
            let name = line
                .get(..pos + " Contribution".len())
                .unwrap_or(line)
                .to_owned();
            if elastic {
                let mut notes = Notes::default();
                if let Some(m) =
                    to_matrix::<6>(&matrix_rows(&b, 1), &name, b.line_no(0), &mut notes)
                {
                    self.elastic
                        .get_or_insert_with(Default::default)
                        .contributions
                        .insert(name, m);
                }
                notes.flush(r);
            }
            return Ok(true);
        }
        if line.trim() == "Elastic Properties" {
            if let Some(b) = read_block(r, line, is_eq, 1)?.filter(|_| elastic) {
                let mut notes = Notes::default();
                let props = process_elastic_properties(&b, &mut notes);
                let sec = self.elastic.get_or_insert_with(Default::default);
                let p = &mut sec.properties;
                p.young_s_modulus = props.young_s_modulus.or(p.young_s_modulus);
                p.poisson_ratios = props.poisson_ratios.or(p.poisson_ratios);
                p.bulk_modulus = props.bulk_modulus.or(p.bulk_modulus);
                p.shear_modulus = props.shear_modulus.or(p.shear_modulus);
                p.speed_of_sound = props.speed_of_sound.or(p.speed_of_sound);
                p.longitudinal_waves = props.longitudinal_waves.or(p.longitudinal_waves);
                p.transverse_waves = props.transverse_waves.or(p.transverse_waves);
                notes.flush(r);
            }
            return Ok(true);
        }

        if line
            .trim_start()
            .starts_with("Ionic contribution to polarisation")
        {
            if let Some(b) = read_block(r, line, contains_eq, 14)?.filter(|_| pol) {
                let mut notes = Notes::default();
                let berry = process_berry(&b, &mut notes);
                self.berry_phase
                    .get_or_insert_with(Default::default)
                    .merge(berry);
                notes.flush(r);
            }
            return Ok(true);
        }
        if line.trim_start().starts_with("Polarisation") {
            if let Some(b) = read_block(r, line, contains_eq, 6)?.filter(|_| pol) {
                let mut notes = Notes::default();
                let berry = process_berry(&b, &mut notes);
                self.berry_phase
                    .get_or_insert_with(Default::default)
                    .merge(berry);
                notes.flush(r);
            }
            return Ok(true);
        }

        Ok(false)
    }
}

// ---------------------------------------------------------------------------
// Block reading and diagnostics
// ---------------------------------------------------------------------------

fn read_block<R: BufRead>(
    r: &mut LineReader<R>,
    first: &str,
    end: fn(&str) -> bool,
    n_end: usize,
) -> Result<Option<Block>, ParseError> {
    Block::read_until(r, first, end, n_end, false)
}

fn is_eq(line: &str) -> bool {
    is_border(line, '=')
}

fn is_dash(line: &str) -> bool {
    is_border(line, '-')
}

fn contains_eq(line: &str) -> bool {
    line.contains('=')
}

/// Warnings and infos raised while processing a block; flushed to the reader afterwards
/// so that the processing functions can keep iterating over the block.
#[derive(Debug, Default)]
struct Notes {
    warnings: Vec<(usize, String)>,
    infos: Vec<(usize, String)>,
}

impl Notes {
    fn warn(&mut self, line: usize, msg: impl Into<String>) {
        self.warnings.push((line, msg.into()));
    }

    fn info(&mut self, line: usize, msg: impl Into<String>) {
        self.infos.push((line, msg.into()));
    }

    fn flush<R: BufRead>(self, r: &mut LineReader<R>) {
        for (line, msg) in self.warnings {
            r.warn_at(line, msg);
        }
        for (line, msg) in self.infos {
            r.info(format!("line {line}: {msg}"));
        }
    }
}

/// Upstream `read_sub`: read lines (after `first`, which is already consumed) from a
/// block cursor until `end` has matched `n_end` times. Returns all lines including `first`.
fn read_sub<'a>(
    cur: &mut Cursor<'a>,
    first: &'a str,
    end: impl Fn(&str) -> bool,
    n_end: usize,
    eof_ok: bool,
    notes: &mut Notes,
) -> Vec<&'a str> {
    let start = cur.line_no();
    let mut out = vec![first];
    let mut found = 0;
    for line in cur.by_ref() {
        out.push(line);
        if end(line) {
            found += 1;
            if found >= n_end {
                return out;
            }
        }
    }
    if !eof_ok {
        notes.warn(start, "truncated file: nested block was not terminated");
    }
    out
}

/// Drop `fore` leading and `back` trailing lines of a slice (`remove_bounds`).
fn trim_lines<'a, 'b>(lines: &'b [&'a str], fore: usize, back: usize) -> &'b [&'a str] {
    let body = lines.get(fore.min(lines.len())..).unwrap_or(&[]);
    body.get(..body.len().saturating_sub(back)).unwrap_or(&[])
}

// ---------------------------------------------------------------------------
// Token helpers
// ---------------------------------------------------------------------------

/// A token that is exactly one CASTEP number (`NUMBER_RE`), e.g. `-0.5`, `1`, `1.0E-03`.
fn num(tok: &str) -> Option<f64> {
    if numbers_in(tok) == [tok] {
        parse_f64(tok)
    } else {
        None
    }
}

/// A token that is exactly one float (`FNUMBER_RE`: must contain a decimal point).
fn fnum(tok: &str) -> Option<f64> {
    let body = tok.strip_prefix(['+', '-']).unwrap_or(tok);
    let (a, b) = body.split_once('.')?;
    let digits = |s: &str| s.bytes().all(|c| c.is_ascii_digit());
    if !digits(a) || !digits(b) || (a.is_empty() && b.is_empty()) {
        return None;
    }
    parse_f64(tok)
}

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// Upstream `ATOM_RE` (`ATOM_NAME_RE` species followed by an index): returns the species
/// text (including any `[label]`), the index and the remainder of the line.
fn atom_head(s: &str) -> Option<(&str, usize, &str)> {
    let s = s.trim_start();
    let b = s.as_bytes();
    if !b.first()?.is_ascii_uppercase() {
        return None;
    }
    let mut i = 1;
    while i < 3 && b.get(i).is_some_and(u8::is_ascii_lowercase) {
        i += 1;
    }
    if b.get(i) == Some(&b':') && b.get(i + 1).is_some_and(|&c| is_word(c)) {
        i += 1;
        while b.get(i).is_some_and(|&c| is_word(c)) {
            i += 1;
        }
    }
    if b.get(i).is_some_and(|&c| is_word(c)) {
        return None;
    }
    let mut end = i;
    let mut j = i;
    while b.get(j).is_some_and(u8::is_ascii_whitespace) {
        j += 1;
    }
    if b.get(j) == Some(&b'[') {
        if let Some(k) = s.get(j + 1..).and_then(|t| t.find(']')) {
            if k > 0 {
                end = j + 1 + k + 1;
            }
        }
    }
    let mut k = end;
    while b.get(k).is_some_and(u8::is_ascii_whitespace) {
        k += 1;
    }
    let digits_start = k;
    while b.get(k).is_some_and(u8::is_ascii_digit) {
        k += 1;
    }
    if k == digits_start {
        return None;
    }
    let index = s.get(digits_start..k)?.parse().ok()?;
    Some((s.get(..end)?, index, s.get(k..)?))
}

/// Find the entry for `(species, index)` in an atom-keyed list, inserting a default one
/// when missing. Keeps the position of the first insertion, as a Python dict does.
fn atom_slot<'a, T: Default>(
    list: &'a mut Vec<AtomEntry<T>>,
    species: &str,
    index: usize,
) -> Option<&'a mut T> {
    let pos = match list
        .iter()
        .position(|e| e.species == species && e.index == index)
    {
        Some(p) => p,
        None => {
            list.push(AtomEntry {
                species: species.to_owned(),
                index,
                value: T::default(),
            });
            list.len() - 1
        }
    };
    list.get_mut(pos).map(|e| &mut e.value)
}

fn to_matrix<const N: usize>(
    rows: &[Vec<f64>],
    what: &str,
    line: usize,
    notes: &mut Notes,
) -> Option<[[f64; N]; N]> {
    let mut out = [[0.0; N]; N];
    let ok = rows.len() == N
        && out
            .iter_mut()
            .zip(rows)
            .all(|(o, r)| match <[f64; N]>::try_from(r.as_slice()) {
                Ok(v) => {
                    *o = v;
                    true
                }
                Err(_) => false,
            });
    if ok {
        Some(out)
    } else {
        notes.warn(
            line,
            format!("{what}: unexpected matrix shape; field skipped"),
        );
        None
    }
}

/// Rows of a block that hold exactly 3 or 6 numbers (`_process_3_6_matrix`), skipping
/// the first `skip` lines.
fn matrix_rows(block: &Block, skip: usize) -> Vec<Vec<f64>> {
    block
        .iter()
        .skip(skip)
        .filter_map(|line| {
            let toks = numbers_in(line);
            if toks.len() != 3 && toks.len() != 6 {
                return None;
            }
            toks.iter().map(|t| parse_f64(t)).collect()
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Sections
// ---------------------------------------------------------------------------

fn is_bond_header(line: &str) -> bool {
    let toks: Vec<&str> = line.split_whitespace().collect();
    toks.windows(3)
        .any(|w| matches!(w, ["Bond", "Population", "Length"]))
        || toks
            .windows(4)
            .any(|w| matches!(w, ["Bond", "Population", "Spin", "Length"]))
}

fn process_mulliken(block: &Block, notes: &mut Notes) -> Vec<AtomEntry<MullikenInfo>> {
    let mut out = Vec::new();
    let mut cur = block.cursor();
    while let Some(line) = cur.next() {
        let lno = cur.line_no();
        let Some((spec, index, rest)) = atom_head(line) else {
            continue;
        };
        let mut toks: Vec<&str> = rest.split_whitespace().collect();
        let spin_sep = toks.first() == Some(&"up:");
        if spin_sep {
            toks.remove(0);
        }
        let vals: Vec<f64> = toks.iter().map_while(|t| num(t)).collect();
        let [s, p, d, f, total, charge, ..] = vals.as_slice() else {
            continue;
        };
        let spin = vals.get(6).copied();
        let mut info = MullikenInfo {
            spin_sep,
            total: *total,
            charge: *charge,
            spin,
            ..Default::default()
        };
        if spin_sep {
            info.up_s = Some(*s);
            info.up_p = Some(*p);
            info.up_d = Some(*d);
            info.up_f = Some(*f);
            info.up_total = Some(*total);
            let dn = cur.next().and_then(parse_dn_line);
            let Some(dn) = dn else {
                notes.warn(lno, "invalid mulliken down-spin line; atom skipped");
                continue;
            };
            let [ds, dp, dd, df, dtot] = dn;
            info.dn_s = Some(ds);
            info.dn_p = Some(dp);
            info.dn_d = Some(dd);
            info.dn_f = Some(df);
            info.dn_total = Some(dtot);
            info.total = total + dtot;
        } else {
            info.s = Some(*s);
            info.p = Some(*p);
            info.d = Some(*d);
            info.f = Some(*f);
        }
        if let Some(slot) = atom_slot(&mut out, spec, index) {
            *slot = info;
        }
    }
    out
}

/// `\s+\d+\s*dn:` followed by five numbers (s, p, d, f, total).
fn parse_dn_line(line: &str) -> Option<[f64; 5]> {
    if !line.starts_with(char::is_whitespace) {
        return None;
    }
    let body = line.trim_start();
    let digits = body.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let after = body.get(digits..)?.trim_start().strip_prefix("dn:")?;
    let vals: Vec<f64> = after.split_whitespace().map_while(num).collect();
    <[f64; 5]>::try_from(vals.get(..5)?).ok()
}

fn process_born(block: &Block, notes: &mut Notes) -> Vec<AtomEntry<ThreeByThreeMatrix>> {
    let mut out = Vec::new();
    let mut cur = block.cursor();
    while let Some(line) = cur.next() {
        let lno = cur.line_no();
        if !line.starts_with(char::is_whitespace) {
            continue;
        }
        let Some((spec, index, rest)) = atom_head(line) else {
            continue;
        };
        let toks: Vec<&str> = rest.split_whitespace().collect();
        let Some(charges) = toks
            .get(..3)
            .and_then(|t| t.iter().map(|x| fnum(x)).collect::<Option<Vec<f64>>>())
        else {
            continue;
        };
        let label = toks
            .get(3)
            .and_then(|t| t.strip_prefix("ID="))
            .filter(|l| !l.is_empty());
        let species = match label {
            Some(l) => format!("{spec} [{l}]"),
            None => spec.to_owned(),
        };
        let (Some(second), Some(third)) = (next_vec3(&mut cur), next_vec3(&mut cur)) else {
            notes.warn(lno, "truncated Born charge block; atom skipped");
            break;
        };
        let (Ok(a), Ok(b), Ok(c)) = (
            <[f64; 3]>::try_from(charges.as_slice()),
            <[f64; 3]>::try_from(second.as_slice()),
            <[f64; 3]>::try_from(third.as_slice()),
        ) else {
            continue;
        };
        if let Some(slot) = atom_slot(&mut out, &species, index) {
            *slot = [a, b, c];
        }
    }
    out
}

fn next_vec3(cur: &mut Cursor<'_>) -> Option<Vec<f64>> {
    cur.next().and_then(all_floats).filter(|v| v.len() == 3)
}

fn process_orbital(block: &Block) -> OrbitalPopulations {
    let mut out = OrbitalPopulations::default();
    for line in block.iter() {
        if let Some((spec, index, rest)) = atom_head(line) {
            let toks: Vec<&str> = rest.split_whitespace().collect();
            let (Some(orb), Some(charge)) = (toks.first(), toks.get(1).and_then(|t| num(t))) else {
                continue;
            };
            if !is_orbital_label(orb) || !rest.starts_with(char::is_whitespace) {
                continue;
            }
            if let Some(slot) = atom_slot(&mut out.atoms, spec, index) {
                slot.insert((*orb).to_owned(), charge);
            }
        } else if let Some(v) = total_line(line) {
            out.total = Some(v);
        } else if line.contains("total projected") {
            out.total_projected = Some(floats_in(line));
        }
    }
    out
}

/// `[SPDF][xyz]?`
fn is_orbital_label(tok: &str) -> bool {
    let mut chars = tok.chars();
    matches!(chars.next(), Some('S' | 'P' | 'D' | 'F'))
        && match chars.next() {
            None => true,
            Some('x' | 'y' | 'z') => chars.next().is_none(),
            Some(_) => false,
        }
}

/// `\s*Total:\s*<number>`
fn total_line(line: &str) -> Option<f64> {
    let rest = line.trim_start().strip_prefix("Total:")?;
    num(rest.split_whitespace().next()?)
}

fn process_bonds(block: &Block, notes: &mut Notes) -> Vec<BondEntry> {
    let mut out: Vec<BondEntry> = Vec::new();
    for (i, line) in block.iter().enumerate() {
        let Some((spec1, ind1, rest)) = atom_head(line) else {
            continue;
        };
        let Some(rest) = rest.trim_start().strip_prefix("--") else {
            continue;
        };
        let Some((spec2, ind2, rest)) = atom_head(rest) else {
            continue;
        };
        let nums: Vec<f64> = rest.split_whitespace().map_while(num).collect();
        let (population, spin, length) = match nums.as_slice() {
            [p, l] => (*p, None, *l),
            [p, s, l, ..] => (*p, Some(*s), *l),
            _ => {
                notes.warn(block.line_no(i), "bond row without population and length");
                continue;
            }
        };
        let atom_1 = AtomIndex::new(spec1, ind1);
        let atom_2 = AtomIndex::new(spec2, ind2);
        let entry = BondEntry {
            atom_1: atom_1.clone(),
            atom_2: atom_2.clone(),
            population,
            spin: spin.filter(|s| *s != 0.0),
            length,
        };
        match out
            .iter()
            .position(|b| b.atom_1 == atom_1 && b.atom_2 == atom_2)
        {
            Some(p) => {
                if let Some(slot) = out.get_mut(p) {
                    *slot = entry;
                }
            }
            None => out.push(entry),
        }
    }
    out
}

fn process_hirshfeld(block: &Block) -> Vec<AtomEntry<f64>> {
    let mut out = Vec::new();
    for line in block.iter() {
        if !line.starts_with(char::is_whitespace) {
            continue;
        }
        let Some((spec, index, rest)) = atom_head(line) else {
            continue;
        };
        if !rest.starts_with(char::is_whitespace) {
            continue;
        }
        let Some(charge) = rest.split_whitespace().next().and_then(fnum) else {
            continue;
        };
        if let Some(slot) = atom_slot(&mut out, spec, index) {
            *slot = charge;
        }
    }
    out
}

/// `\s+ELF\s+\d+\s+(FNUMBER)`
fn elf_value(line: &str) -> Option<f64> {
    if !line.starts_with(char::is_whitespace) {
        return None;
    }
    let mut toks = line.split_whitespace();
    if toks.next()? != "ELF" {
        return None;
    }
    let idx = toks.next()?;
    if idx.is_empty() || !idx.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    fnum(toks.next()?)
}

/// Recognise the magres table titles; returns the task index into [`MAGRES_TASKS`].
fn magres_task(line: &str) -> Option<usize> {
    let t = line.trim();
    let inner = t.strip_prefix('|')?.strip_suffix('|')?.trim();
    match inner {
        "Chemical Shielding Tensor" => Some(0),
        "Chemical Shielding and Electric Field Gradient Tensors" => Some(1),
        "Electric Field Gradient Tensor" => Some(2),
        "Isotropic J-coupling" | "Anisotropic J-coupling" => Some(3),
        "Hyperfine Tensor" => Some(4),
        _ => None,
    }
}

fn process_magres(block: &Block, task: usize) -> MagresBlock {
    let mut out = MagresBlock {
        task: MAGRES_TASKS
            .get(task)
            .copied()
            .unwrap_or_default()
            .to_owned(),
        atoms: Vec::new(),
    };
    for line in block.iter() {
        let Some((spec, index, values)) = magres_row(line, task) else {
            continue;
        };
        if let Some(slot) = atom_slot(&mut out.atoms, &spec, index) {
            *slot = values;
        }
    }
    out
}

/// One row of a magres table. Columns are separated by `|`, which is spaced out so that
/// every field is a whitespace token.
fn magres_row(line: &str, task: usize) -> Option<(String, usize, MagresValues)> {
    let t = line.trim_start().strip_prefix('|')?;
    let body = if task == 3 {
        t.trim_start().trim_start_matches('*')
    } else {
        t
    };
    let (spec, index, rest) = atom_head(body)?;
    let spaced = rest.replace('|', " | ");
    let toks: Vec<&str> = spaced.split_whitespace().collect();
    let pipe_at = match task {
        0 => 3,
        1 => 5,
        2 => 2,
        3 => 5,
        _ => 1,
    };
    if toks.get(pipe_at) != Some(&"|") {
        return None;
    }
    let num_at = |i: usize| toks.get(i).and_then(|t| num(t));
    let asym_at = |i: usize| -> Option<Option<f64>> {
        match toks.get(i)? {
            &"N/A" => Some(None),
            tok => fnum(tok).map(Some),
        }
    };
    let mut v = MagresValues::default();
    match task {
        0 => {
            v.cs_iso = Some(num_at(0)?);
            v.cs_aniso = Some(num_at(1)?);
            v.asym = Some(asym_at(2)?);
        }
        1 => {
            v.cs_iso = Some(num_at(0)?);
            v.cs_aniso = Some(num_at(1)?);
            v.asym = Some(asym_at(2)?);
            v.cq = Some(num_at(3)?);
            v.eta = Some(num_at(4)?);
        }
        2 => {
            v.cq = Some(num_at(0)?);
            v.asym = Some(asym_at(1)?);
        }
        3 => {
            v.fermi_contact = Some(num_at(0)?);
            v.spin_dipolar = Some(num_at(1)?);
            v.paramagnetic = Some(num_at(2)?);
            v.diamagnetic = Some(num_at(3)?);
            v.total = Some(num_at(4)?);
        }
        _ => v.hf_iso = Some(num_at(0)?),
    }
    Some((spec.to_owned(), index, v))
}

fn process_elastic_properties(block: &Block, notes: &mut Notes) -> ElasticProperties {
    let mut out = ElasticProperties::default();
    let mut cur = block.cursor();
    while let Some(line) = cur.next() {
        let lno = cur.line_no();
        if line.contains("::") {
            let key = normalise_key(line.split("::").next().unwrap_or_default());
            let vals = floats_in(line);
            let vec3 = || -> Option<ThreeVector> { <[f64; 3]>::try_from(vals.as_slice()).ok() };
            match key.as_str() {
                "young_s_modulus" => out.young_s_modulus = vec3(),
                "bulk_modulus" => out.bulk_modulus = vec3(),
                "shear_modulus" => out.shear_modulus = vec3(),
                "poisson_ratios" => {
                    out.poisson_ratios = <[f64; 6]>::try_from(vals.as_slice()).ok();
                }
                "longitudinal_waves" => out.longitudinal_waves = vals.first().copied(),
                "transverse_waves" => out.transverse_waves = vals.first().copied(),
                _ => notes.info(
                    lno,
                    format!("unrecognised elastic property {key:?} dropped"),
                ),
            }
            if matches!(
                key.as_str(),
                "young_s_modulus" | "bulk_modulus" | "shear_modulus"
            ) && vec3().is_none()
            {
                notes.warn(
                    lno,
                    format!("elastic property {key:?} has unexpected length"),
                );
            }
        } else if line.contains("Speed of Sound") {
            let lines = read_sub(&mut cur, line, |l| l.trim().is_empty(), 1, false, notes);
            let rows: Vec<Vec<f64>> = lines
                .iter()
                .map(|l| floats_in(l))
                .filter(|v| !v.is_empty())
                .collect();
            out.speed_of_sound = to_matrix::<3>(&rows, "speed of sound", lno, notes);
        }
    }
    out
}

fn process_berry(block: &Block, notes: &mut Notes) -> BerryPhase {
    let mut out = BerryPhase::default();
    let mut cur = block.cursor();
    while let Some(line) = cur.next() {
        let lno = cur.line_no();
        if line.contains("Ionic contribution to polarisation") {
            let Some(hdr) = pol_header(line) else {
                continue;
            };
            let lines = read_sub(&mut cur, line, contains_eq, 2, false, notes);
            let body = trim_lines(&lines, 3, 1);
            let Some((total_row, ion_rows)) = body.split_last() else {
                continue;
            };
            let total: Option<ThreeVector> = floats_in(total_row)
                .get(2..)
                .and_then(|v| <[f64; 3]>::try_from(v).ok());
            let Some(total) = total else {
                notes.warn(lno, "ionic contribution total is not three values");
                continue;
            };
            let mut ions = Vec::new();
            for row in ion_rows {
                match parse_ion_row(row) {
                    Some(ion) => ions.push(ion),
                    None => notes.warn(lno, format!("invalid ionic contribution row {row:?}")),
                }
            }
            out.ionic_contribution_to_polarisation = Some(IonicContribution {
                units: hdr.unit.to_owned(),
                total,
                ions,
            });
        } else if let Some((key, unit, val)) = pol_table(line) {
            let pv = PolarisationVector {
                units: unit.to_owned(),
                val,
            };
            match key {
                "ionic" => out.ionic = Some(pv),
                "elec" => out.elec = Some(pv),
                _ => out.total = Some(pv),
            }
        } else if let Some(hdr) = pol_header(line) {
            let lines = read_sub(&mut cur, line, contains_eq, 2, true, notes);
            let body = trim_lines(&lines, 2, 1);
            if hdr.key == "polarisation" && !line.contains("Quantum") {
                let pol = out.polarisation.get_or_insert_with(Default::default);
                let subkey_is_val = hdr.unit != "phase";
                let table = if subkey_is_val {
                    pol.units = Some(hdr.unit.to_owned());
                    pol.val.get_or_insert_with(Default::default)
                } else {
                    pol.phase.get_or_insert_with(Default::default)
                };
                for row in body {
                    if let Some(label) = row.split_whitespace().next() {
                        table.insert(label.to_owned(), floats_in(row));
                    }
                }
            } else if hdr.key == "polarisation" {
                let pol = out.polarisation.get_or_insert_with(Default::default);
                for row in trim_lines(body, 1, 0) {
                    let v = floats_in(row);
                    let [_, x, y, z, elec, ionic, total, quantum] = v.as_slice() else {
                        notes.warn(lno, format!("invalid quantum polarisation row {row:?}"));
                        continue;
                    };
                    let entry = PolarisationDirection {
                        direction: [*x, *y, *z],
                        elec: *elec,
                        ionic: *ionic,
                        total: *total,
                        quantum: *quantum,
                        units: hdr.unit.to_owned(),
                    };
                    match pol
                        .directions
                        .iter()
                        .position(|d| d.direction == entry.direction)
                    {
                        Some(p) => {
                            if let Some(slot) = pol.directions.get_mut(p) {
                                *slot = entry;
                            }
                        }
                        None => pol.directions.push(entry),
                    }
                }
            } else if hdr.key == "volume_polarisation" {
                let mut vol = VolumePolarisation {
                    units: hdr.unit.to_owned(),
                    ..Default::default()
                };
                for row in body {
                    let Some(label) = row.split_whitespace().next() else {
                        continue;
                    };
                    let v = floats_in(row).try_into_vec3();
                    match label {
                        "Electronic" => vol.electronic = v,
                        "Ionic" => vol.ionic = v,
                        "Total" => vol.total = v,
                        _ => {}
                    }
                }
                out.volume_polarisation = Some(vol);
            }
        }
    }
    out
}

trait IntoVec3 {
    fn try_into_vec3(self) -> Option<ThreeVector>;
}

impl IntoVec3 for Vec<f64> {
    fn try_into_vec3(self) -> Option<ThreeVector> {
        <[f64; 3]>::try_from(self.as_slice()).ok()
    }
}

fn parse_ion_row(row: &str) -> Option<IonContribution> {
    let toks: Vec<&str> = row.split_whitespace().collect();
    let [ni, nsp, _z, a, b, c, pol @ ..] = toks.as_slice() else {
        return None;
    };
    let pol: Vec<f64> = pol.iter().map(|t| parse_f64(t)).collect::<Option<_>>()?;
    Some(IonContribution {
        species: parse_index(nsp)?,
        ion: parse_index(ni)?,
        coords: [parse_f64(a)?, parse_f64(b)?, parse_f64(c)?],
        polarisation: pol.try_into_vec3()?,
    })
}

fn parse_index(tok: &str) -> Option<usize> {
    tok.parse().ok()
}

/// `(?P<key>[\w\s]+)\s*\((?P<unit>[^)]+)\)` anchored at the start of the line.
struct PolHeader<'a> {
    key: String,
    unit: &'a str,
}

fn pol_header(line: &str) -> Option<PolHeader<'_>> {
    let t = line.trim_start();
    let open = t.find('(')?;
    let key = t.get(..open)?;
    if !key
        .chars()
        .all(|c| c.is_alphanumeric() || c == '_' || c.is_whitespace())
    {
        return None;
    }
    let rest = t.get(open + 1..)?;
    let unit = rest.get(..rest.find(')')?)?;
    if unit.is_empty() {
        return None;
    }
    Some(PolHeader {
        key: normalise_key(key),
        unit,
    })
}

/// `(?P<key>Ionic|Elec|Total)[^:]+:` then three numbers and `(unit)`.
fn pol_table(line: &str) -> Option<(&'static str, &str, ThreeVector)> {
    for key in ["Ionic", "Elec", "Total"] {
        for (pos, _) in line.match_indices(key) {
            let Some(after) = line.get(pos + key.len()..) else {
                continue;
            };
            let Some(colon) = after.find(':') else {
                continue;
            };
            if colon == 0 {
                continue;
            }
            let Some(vals) = after.get(colon + 1..) else {
                continue;
            };
            let Some((nums, rest)) = vals.split_once('(') else {
                continue;
            };
            let Some(unit) = rest.split_once(')').map(|(u, _)| u) else {
                continue;
            };
            let toks: Vec<f64> = nums.split_whitespace().filter_map(num).collect();
            let name = match key {
                "Ionic" => "ionic",
                "Elec" => "elec",
                _ => "total",
            };
            if nums.split_whitespace().count() == 3 && !unit.is_empty() {
                if let Ok(v) = <[f64; 3]>::try_from(toks.as_slice()) {
                    return Some((name, unit, v));
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atom_heads() {
        assert_eq!(atom_head("  Si  1  x"), Some(("Si", 1, "  x")));
        assert_eq!(atom_head("C:tag 12 y"), Some(("C:tag", 12, " y")));
        assert_eq!(atom_head("Si [lbl] 3"), Some(("Si [lbl]", 3, "")));
        assert_eq!(atom_head("Siab 1"), None);
        assert_eq!(atom_head("si 1"), None);
        assert_eq!(atom_head("Si x"), None);
    }

    #[test]
    fn numeric_tokens() {
        assert_eq!(num("-0.5"), Some(-0.5));
        assert_eq!(num("1"), Some(1.0));
        assert_eq!(num("--.--"), None);
        assert_eq!(fnum("1"), None);
        assert_eq!(fnum("-.5"), Some(-0.5));
        assert_eq!(fnum("N/A"), None);
    }

    #[test]
    fn pol_headers() {
        let h = pol_header("  Polarisation (C/m^2) in Recip").unwrap();
        assert_eq!((h.key.as_str(), h.unit), ("polarisation", "C/m^2"));
        assert!(pol_header("Electronic polarisation 0.1").is_none());
        assert!(pol_header("G_1: (1.0) x").is_none());
    }

    #[test]
    fn pol_table_row() {
        let (k, u, v) =
            pol_table(" Elec  Polarisation (Cartesian Basis):  0.0 0.0 -0.01 (e/bohr^2)").unwrap();
        assert_eq!((k, u, v), ("elec", "e/bohr^2", [0.0, 0.0, -0.01]));
        assert!(pol_table("Ionic contribution to polarisation (phase) [-1:1]").is_none());
    }

    #[test]
    fn magres_rows() {
        let (s, i, v) = magres_row(
            "  |    C:tag            2              162.00     175.31      N/A    |",
            0,
        )
        .unwrap();
        assert_eq!((s.as_str(), i), ("C:tag", 2));
        assert_eq!(v.asym, Some(None));
        assert!(magres_row("  |    C                2    --.--   |", 0).is_none());
    }

    #[test]
    fn dn_lines() {
        assert_eq!(
            parse_dn_line("                  1   dn:     0.341   0.097   1.735   0.000   2.174"),
            Some([0.341, 0.097, 1.735, 0.0, 2.174])
        );
        assert_eq!(parse_dn_line("1 dn: 1 2 3 4 5"), None);
    }

    #[test]
    fn elf_rows() {
        assert_eq!(elf_value(" ELF        1 0.506189"), Some(0.506189));
        assert_eq!(elf_value("ELF 1 0.5"), None);
    }
}
