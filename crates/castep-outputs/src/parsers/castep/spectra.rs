//! Spectroscopy and phonon sections of `.castep` files: phonon q-points and their
//! character tables, phonon symmetry analysis, dynamical matrix, Raman tensors,
//! optical response, atomic displacements, thermodynamics, TDDFT excitations and
//! band-structure tables.

use std::io::BufRead;

use serde::{Deserialize, Serialize};

use super::block::Block;
use super::util::{floats_in, is_border, normalise_string, numbers_in};
use super::{CastepFilters, Ctx};
use crate::error::ParseError;
use crate::num::{floats_n, parse_f64, parse_i64, parse_usize};
use crate::reader::LineReader;
use crate::types::{AtomEntry, Complex, SixVector, ThreeByThreeMatrix, ThreeVector};

/// One entry of a phonon character table (`(symmetry operation, value)` pair).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct CharValue {
    /// Symmetry operation label, e.g. `E`, `2'`, `m_v`.
    pub operation: String,
    pub value: i64,
}

/// Group-theory character table row for one irreducible representation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct CharTable {
    pub chars: Vec<CharValue>,
    /// Multiplicity.
    pub mul: i64,
    /// Irreducible representation.
    pub rep: String,
    /// Optional representation name (first label after the representation).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// Phonon data at one q-point. Per-mode lists are dropped when empty, and
/// per-mode optional values are `None` where the mode line lacks them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct QData {
    /// Q-point in 1/Angstrom.
    pub qpt: ThreeVector,
    /// Mode indices.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub n: Vec<usize>,
    /// Frequencies in cm^-1.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub frequency: Vec<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub irrep: Vec<Option<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ir_intensity: Vec<Option<f64>>,
    /// `Y` or `N` per mode.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ir_active: Vec<Option<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub raman_intensity: Vec<Option<f64>>,
    /// `Y` or `N` per mode.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub raman_active: Vec<Option<String>>,
    /// LO-TO shifted per mode; dropped when no mode is LO-shifted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lo_shifted: Vec<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub char_table: Vec<CharTable>,
}

/// Symmetry analysis report for phonon calculations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct PhononSymmetryReport {
    /// Class/type of analysis.
    pub title: String,
    /// Matrix of symmetry labels (integers and floats are both stored as `f64`).
    pub mat: Vec<Vec<f64>>,
}

/// Raman susceptibility of one mode.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct RamanReport {
    /// Raman susceptibility tensor.
    pub tensor: ThreeByThreeMatrix,
    /// Trace of the tensor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<f64>,
    /// `sum_i s_ii^2 - sum_ij s_ij s_ji` style invariant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ii: Option<f64>,
    /// Depolarisation ratio.
    pub depolarisation: Option<f64>,
}

/// Thermodynamic properties tabulated against temperature.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct Thermodynamics {
    /// Zero-point energy in eV.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zero_point_energy: Option<f64>,
    /// Temperature in K.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub t: Vec<f64>,
    /// Temperature dependence of energy in eV.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub e: Vec<f64>,
    /// Free energy in eV.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub f: Vec<f64>,
    /// Entropy in J/mol/K.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub s: Vec<f64>,
    /// Heat capacity in J/mol/K.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cv: Vec<f64>,
}

/// Atomic displacement parameters (`U11 U22 U33 U23 U31 U12`) at one temperature.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct TemperatureDisplacements {
    /// Temperature in K.
    pub temperature: f64,
    pub atoms: Vec<AtomEntry<SixVector>>,
}

/// One TDDFT excitation state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct TddftData {
    /// State energy in eV.
    pub energy: f64,
    /// Estimated error.
    pub error: f64,
    /// Classification such as `Singlet` or `spurious`.
    pub r#type: String,
}

/// Band-structure table at one k-point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct BandStructure {
    pub spin: i64,
    pub kx: f64,
    pub ky: f64,
    pub kz: f64,
    pub kpgrp: i64,
    pub band: Vec<i64>,
    /// Energy in eV for each band in `band`.
    pub energy: Vec<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct SpectraSections {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phonons: Option<Vec<QData>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub phonon_symmetry_analysis: Vec<PhononSymmetryReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dynamical_matrix: Option<Vec<Vec<Complex>>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub raman: Vec<Vec<RamanReport>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub optical_permittivity: Option<ThreeByThreeMatrix>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dc_permittivity: Option<ThreeByThreeMatrix>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub optical_polarisability: Option<ThreeByThreeMatrix>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub static_polarisability: Option<ThreeByThreeMatrix>,
    /// Non-linear optical susceptibility rows (3 or 6 values each).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nlo: Option<Vec<Vec<f64>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub atomic_displacements: Option<Vec<TemperatureDisplacements>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thermodynamics: Option<Thermodynamics>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tddft: Option<Vec<TddftData>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bs: Option<Vec<BandStructure>>,
}

impl SpectraSections {
    /// Try to recognise a section starting at `line`; if so consume it (reading
    /// further lines from `r` as needed) and return `Ok(true)`.
    pub(super) fn handle<R: BufRead>(
        &mut self,
        line: &str,
        r: &mut LineReader<R>,
        ctx: &Ctx,
    ) -> Result<bool, ParseError> {
        if line.contains("Vibrational Frequencies") {
            let Some(block) = Block::read_until(r, line, is_eq_rule, 1, false)? else {
                return Ok(true);
            };
            if ctx.wants(CastepFilters::PHONON) {
                self.phonons = Some(process_phonon(&block, r));
            }
        } else if line.contains("Phonon Symmetry Analysis") {
            let Some(block) = Block::read_until(r, line, is_blank, 1, false)? else {
                return Ok(true);
            };
            if ctx.wants(CastepFilters::PHONON) {
                self.phonon_symmetry_analysis
                    .extend(process_phonon_sym(&block, r));
            }
        } else if line.trim() == "Dynamical matrix" {
            let Some(block) = Block::read_until(r, line, |l| is_border(l, '-'), 1, false)? else {
                return Ok(true);
            };
            if ctx.wants(CastepFilters::PHONON) {
                self.dynamical_matrix = process_dynamical_matrix(&block, r);
            }
        } else if is_raman_start(line) {
            let Some(block) = Block::read_until(r, line, is_blank, 1, false)? else {
                return Ok(true);
            };
            if ctx.wants(CastepFilters::PHONON) {
                self.raman.push(process_raman(&block, r));
            }
        } else if is_ws_prefixed(line, "Optical Permittivity") {
            let Some(block) = Block::read_until(r, line, is_optics_end, 1, false)? else {
                return Ok(true);
            };
            if ctx.wants(CastepFilters::OPTICS) {
                let (fst, snd) = process_matrix(&block, r, true);
                self.optical_permittivity = to_three_by_three(fst, &block, r);
                self.dc_permittivity = snd
                    .filter(|m| !m.is_empty())
                    .and_then(|m| to_three_by_three(m, &block, r));
            }
        } else if is_polarisability_start(line) {
            let Some(block) = Block::read_until(r, line, is_optics_end, 1, false)? else {
                return Ok(true);
            };
            if ctx.wants(CastepFilters::OPTICS) {
                let (fst, snd) = process_matrix(&block, r, true);
                self.optical_polarisability = to_three_by_three(fst, &block, r);
                self.static_polarisability = snd
                    .filter(|m| !m.is_empty())
                    .and_then(|m| to_three_by_three(m, &block, r));
            }
        } else if is_ws_prefixed(line, "Nonlinear Optical Susceptibility") {
            let Some(block) = Block::read_until(r, line, is_optics_end, 1, false)? else {
                return Ok(true);
            };
            if ctx.wants(CastepFilters::OPTICS) {
                self.nlo = Some(process_matrix(&block, r, false).0);
            }
        } else if line.trim() == "Atomic Displacement Parameters (A**2)" {
            let Some(block) = Block::read_until(r, line, |l| is_border(l, '-'), 3, false)? else {
                return Ok(true);
            };
            if ctx.wants(CastepFilters::THERMODYNAMICS) {
                self.atomic_displacements = Some(process_atom_disp(&block));
            }
        } else if line.trim() == "Thermodynamics" {
            let Some(block) = Block::read_until(r, line, |l| is_border(l, '-'), 3, false)? else {
                return Ok(true);
            };
            if ctx.wants(CastepFilters::THERMODYNAMICS) {
                self.thermodynamics = Some(process_thermodynamics(&block, r));
            }
        } else if is_tddft_start(line) {
            let Some(block) = Block::read_until(r, line, is_tddft_end, 2, false)? else {
                return Ok(true);
            };
            if ctx.wants(CastepFilters::TDDFT) {
                self.tddft = Some(process_tddft(&block));
            }
        } else if is_bs_start(line) {
            let Some(block) = Block::read_until(r, line, |l| is_border(l, '='), 1, false)? else {
                return Ok(true);
            };
            if ctx.wants(CastepFilters::BS) {
                self.bs = Some(process_band_structure(&block));
            }
        } else {
            return Ok(false);
        }
        Ok(true)
    }
}

// ---------------------------------------------------------------------------
// Section recognisers (hand-written equivalents of the upstream regexes)
// ---------------------------------------------------------------------------

fn is_blank(line: &str) -> bool {
    line.trim().is_empty()
}

/// `^\s*=+\s*$`
fn is_eq_rule(line: &str) -> bool {
    is_border(line, '=')
}

/// `^ =+$` (exactly one leading space, then only `=`).
fn is_optics_end(line: &str) -> bool {
    line.strip_prefix(' ')
        .is_some_and(|r| !r.is_empty() && r.bytes().all(|b| b == b'='))
}

/// `^\s+<text>`
fn is_ws_prefixed(line: &str, text: &str) -> bool {
    line.starts_with(char::is_whitespace) && line.trim_start().starts_with(text)
}

fn is_polarisability_start(line: &str) -> bool {
    if !line.starts_with(char::is_whitespace) {
        return false;
    }
    line.trim_start()
        .strip_prefix("Polarisabilit")
        .is_some_and(|r| r.starts_with('y') || r.starts_with("ies"))
}

/// `^\s*\+\s*Raman Susceptibility Tensors[^+]*\+\s*$`
fn is_raman_start(line: &str) -> bool {
    let t = line.trim();
    let Some(body) = t.strip_prefix('+').map(str::trim_start) else {
        return false;
    };
    let Some(inner) = body.strip_suffix('+') else {
        return false;
    };
    inner.starts_with("Raman Susceptibility Tensors") && !inner.contains('+')
}

/// `^\s*\+\s*-+\s*\+\s*$` / `^\s*\+\s*=+\s*\+\s*$` style rules.
fn is_plus_rule(line: &str) -> bool {
    let t = line.trim();
    let Some(inner) = t.strip_prefix('+').and_then(|b| b.trim().strip_suffix('+')) else {
        return false;
    };
    let inner = inner.trim();
    !inner.is_empty() && inner.bytes().all(|b| b == b'-' || b == b'=')
}

/// `^\s*\+\s*TDDFT excitation energies\s*\+\s*TDDFT\s*$`
fn is_tddft_start(line: &str) -> bool {
    let t = line.trim();
    let Some(body) = t.strip_prefix('+') else {
        return false;
    };
    let Some(body) = body
        .trim()
        .strip_prefix("TDDFT excitation energies")
        .and_then(|b| b.trim().strip_prefix('+'))
    else {
        return false;
    };
    body.trim() == "TDDFT"
}

/// `^\s*\+\s*=+\s*\+\s*TDDFT\s*$`
fn is_tddft_end(line: &str) -> bool {
    let t = line.trim();
    let Some(inner) = t
        .strip_prefix('+')
        .map(str::trim)
        .and_then(|b| b.strip_suffix("TDDFT"))
        .map(str::trim_end)
        .and_then(|b| b.strip_suffix('+'))
    else {
        return false;
    };
    let inner = inner.trim();
    !inner.is_empty() && inner.bytes().all(|b| b == b'=')
}

/// `^\s*(B A N D|Band Structure Calculation)[^+]+\+` wrapped in `+` borders.
fn is_bs_start(line: &str) -> bool {
    let t = line.trim();
    let Some(body) = t.strip_prefix('+').map(str::trim_start) else {
        return false;
    };
    let Some(inner) = body.strip_suffix('+') else {
        return false;
    };
    if inner.contains('+') {
        return false;
    }
    inner
        .strip_prefix("B A N D")
        .or_else(|| inner.strip_prefix("Band Structure Calculation"))
        .is_some_and(|rest| !rest.is_empty())
}

// ---------------------------------------------------------------------------
// Token helpers
// ---------------------------------------------------------------------------

/// Split off the first whitespace-delimited token; the rest is returned unmodified
/// after leading whitespace has been removed.
fn split_tok(s: &str) -> Option<(&str, &str)> {
    let s = s.trim_start();
    if s.is_empty() {
        return None;
    }
    let end = s.find(char::is_whitespace).unwrap_or(s.len());
    Some((s.get(..end)?, s.get(end..)?))
}

fn is_digits(tok: &str) -> bool {
    !tok.is_empty() && tok.bytes().all(|b| b.is_ascii_digit())
}

/// A float token as the upstream `FNUMBER` pattern requires: it has a decimal point.
fn fnumber(tok: &str) -> Option<f64> {
    if tok.contains('.') {
        parse_f64(tok)
    } else {
        None
    }
}

/// Every numeric substring of `line` as `f64`; `None` if any fails to convert.
fn row_values(line: &str) -> Option<Vec<f64>> {
    numbers_in(line).into_iter().map(parse_f64).collect()
}

fn drop_if_all_none<T>(v: &mut Vec<Option<T>>) {
    if v.iter().all(Option::is_none) {
        v.clear();
    }
}

// ---------------------------------------------------------------------------
// Phonons
// ---------------------------------------------------------------------------

/// `\s+\+\s+q-pt=\s*INT\s+\((x y z)\)\s+FNUMBER\s+\+`
fn parse_qpt_line(line: &str) -> Option<ThreeVector> {
    if !line.starts_with(char::is_whitespace) {
        return None;
    }
    let body = line.trim_start().strip_prefix('+')?.trim_start();
    let body = body.strip_prefix("q-pt=")?;
    let (int_part, rest) = body.split_once('(')?;
    parse_i64(int_part.trim())?;
    let (inside, tail) = rest.split_once(')')?;
    let qpt = floats_n::<3>(inside)?;
    let (freq, after) = split_tok(tail)?;
    fnumber(freq)?;
    after.trim_start().starts_with('+').then_some(qpt)
}

/// One mode row of a phonon table.
struct ModeRow {
    n: usize,
    frequency: f64,
    irrep: Option<String>,
    lo: bool,
    ir_intensity: Option<f64>,
    ir_active: Option<String>,
    raman_intensity: Option<f64>,
    raman_active: Option<String>,
}

/// Single-letter irreducible-representation label (`a`..`z`, `A`..`V` but not `N`).
fn is_irrep(tok: &str) -> bool {
    let mut cs = tok.chars();
    match (cs.next(), cs.next()) {
        (Some(c), None) => matches!(c, 'a'..='z' | 'A'..='V') && c != 'N',
        _ => false,
    }
}

/// `\s+\+\s+(N)\s+(freq)\s*(irrep)?\s*(LO)?\s*(ir)?\s*([YN])?\s*(raman)?\s*([YN])?\s*\+`
fn parse_mode_line(line: &str) -> Option<ModeRow> {
    if !line.starts_with(char::is_whitespace) {
        return None;
    }
    let body = line.trim_start().strip_prefix('+')?;
    if !body.starts_with(char::is_whitespace) {
        return None;
    }
    let body = body.get(..body.rfind('+')?)?;
    let mut toks = body.split_whitespace();
    let n_tok = toks.next()?;
    if !is_digits(n_tok) {
        return None;
    }
    let mut row = ModeRow {
        n: n_tok.parse().ok()?,
        frequency: fnumber(toks.next()?)?,
        irrep: None,
        lo: false,
        ir_intensity: None,
        ir_active: None,
        raman_intensity: None,
        raman_active: None,
    };
    for tok in toks {
        let fresh = !row.lo && row.ir_intensity.is_none() && row.ir_active.is_none();
        if tok == "LO" {
            row.lo = true;
        } else if fresh && row.irrep.is_none() && is_irrep(tok) {
            row.irrep = Some(tok.to_owned());
        } else if let Some(v) = fnumber(tok) {
            if row.ir_intensity.is_none() && row.ir_active.is_none() {
                row.ir_intensity = Some(v);
            } else if row.raman_intensity.is_none() && row.raman_active.is_none() {
                row.raman_intensity = Some(v);
            } else {
                return None;
            }
        } else if tok == "Y" || tok == "N" {
            if row.ir_active.is_none() {
                row.ir_active = Some(tok.to_owned());
            } else if row.raman_active.is_none() {
                row.raman_active = Some(tok.to_owned());
            } else {
                return None;
            }
        } else {
            return None;
        }
    }
    Some(row)
}

fn finish_qdata(mut q: QData) -> QData {
    drop_if_all_none(&mut q.irrep);
    drop_if_all_none(&mut q.ir_intensity);
    drop_if_all_none(&mut q.ir_active);
    drop_if_all_none(&mut q.raman_intensity);
    drop_if_all_none(&mut q.raman_active);
    if q.lo_shifted.iter().all(|lo| !lo) {
        q.lo_shifted.clear();
    }
    q
}

fn push_mode(q: &mut QData, m: ModeRow) {
    q.n.push(m.n);
    q.frequency.push(m.frequency);
    q.irrep.push(m.irrep);
    q.lo_shifted.push(m.lo);
    q.ir_intensity.push(m.ir_intensity);
    q.ir_active.push(m.ir_active);
    q.raman_intensity.push(m.raman_intensity);
    q.raman_active.push(m.raman_active);
}

/// `Rep\s+Mul` anywhere in the line.
fn is_char_table_start(line: &str) -> bool {
    line.split_whitespace()
        .collect::<Vec<_>>()
        .windows(2)
        .any(|w| w == ["Rep", "Mul"])
}

/// Does the line contain a run of four or more `-` or `=`?
fn has_long_rule(line: &str) -> bool {
    line.as_bytes()
        .windows(4)
        .any(|w| w.iter().all(|b| *b == b'-' || *b == b'='))
}

/// Parse the rows of one character table. `header` is the `Rep Mul ...` line; the
/// following separator line and the closing rule are part of `rows`.
fn parse_char_table<R: BufRead>(
    header: &str,
    rows: &[&str],
    r: &mut LineReader<R>,
    start_line: usize,
) -> Vec<CharTable> {
    let headers: Vec<&str> = header.split_whitespace().skip(4).collect();
    let mut out = Vec::new();
    for row in rows.iter().skip(2) {
        if has_long_rule(row) || row.starts_with(" Sum over") {
            break;
        }
        if row.starts_with(" *** Warning") || row.starts_with('?') {
            break;
        }
        let parts: Vec<&str> = row.split('|').collect();
        let [head, tail] = parts.as_slice() else {
            r.warn_at(
                start_line,
                format!("unparseable character table row: {row:?}"),
            );
            continue;
        };
        let htoks: Vec<&str> = head.split_whitespace().collect();
        let (Some(rep), Some(mul_tok)) = (htoks.get(1), htoks.last()) else {
            r.warn_at(
                start_line,
                format!("unparseable character table row: {row:?}"),
            );
            continue;
        };
        if htoks.len() < 3 {
            r.warn_at(
                start_line,
                format!("unparseable character table row: {row:?}"),
            );
            continue;
        }
        let name = htoks.get(2..htoks.len() - 1).and_then(|n| n.first());
        let vtoks: Vec<&str> = tail.split_whitespace().collect();
        let vals: Option<Vec<i64>> = vtoks
            .get(..vtoks.len().saturating_sub(1))
            .unwrap_or_default()
            .iter()
            .map(|t| parse_i64(t))
            .collect();
        let (Some(mul), Some(vals)) = (parse_i64(mul_tok), vals) else {
            r.warn_at(
                start_line,
                format!("non-integer character table row: {row:?}"),
            );
            continue;
        };
        let chars = headers
            .iter()
            .zip(vals)
            .map(|(op, value)| CharValue {
                operation: (*op).to_owned(),
                value,
            })
            .collect();
        out.push(CharTable {
            chars,
            mul,
            rep: (*rep).to_owned(),
            name: name.map(|n| (*n).to_owned()),
        });
    }
    out
}

fn process_phonon<R: BufRead>(block: &Block, r: &mut LineReader<R>) -> Vec<QData> {
    let mut accum = Vec::new();
    let mut cur: Option<QData> = None;
    let mut lines = block.cursor();
    while let Some(line) = lines.next() {
        if let Some(qpt) = parse_qpt_line(line) {
            if let Some(done) = cur.take() {
                accum.push(finish_qdata(done));
            }
            cur = Some(QData {
                qpt,
                ..Default::default()
            });
        } else if let Some(mode) = parse_mode_line(line) {
            if let Some(q) = cur.as_mut() {
                push_mode(q, mode);
            }
        } else if is_char_table_start(line) {
            let mut rows: Vec<&str> = vec![line];
            for cl in lines.by_ref() {
                rows.push(cl);
                if is_plus_rule(cl) {
                    break;
                }
            }
            let table = parse_char_table(line, &rows, r, block.line_no(0));
            if let Some(q) = cur.as_mut() {
                q.char_table = table;
            }
        }
    }
    if let Some(done) = cur {
        accum.push(finish_qdata(done));
    }
    accum
}

fn process_phonon_sym<R: BufRead>(
    block: &Block,
    r: &mut LineReader<R>,
) -> Option<PhononSymmetryReport> {
    let mut lines = block.cursor();
    let head = lines.next()?;
    let Some(title) = head.split(':').nth(1) else {
        r.warn_at(
            block.start_line,
            "phonon symmetry analysis header has no title",
        );
        return None;
    };
    let title = normalise_string(title);
    lines.next();
    let mat = lines
        .filter_map(|l| row_values(l).filter(|v| !v.is_empty()))
        .collect();
    Some(PhononSymmetryReport { title, mat })
}

fn process_dynamical_matrix<R: BufRead>(
    block: &Block,
    r: &mut LineReader<R>,
) -> Option<Vec<Vec<Complex>>> {
    let mut lines = block.cursor();
    lines.next();
    lines.next();
    let mut real = Vec::new();
    let mut found_imag = false;
    for line in lines.by_ref() {
        if line.contains("Ion") {
            found_imag = true;
            break;
        }
        match row_values(line) {
            Some(v) if !v.is_empty() => real.push(v.into_iter().skip(2).collect::<Vec<f64>>()),
            Some(_) => {}
            None => {
                r.warn_at(block.start_line, "unparseable dynamical matrix row");
                return None;
            }
        }
    }
    if !found_imag {
        r.warn_at(
            block.start_line,
            "dynamical matrix has no imaginary part; skipped",
        );
        return None;
    }
    let imag: Vec<Vec<f64>> = lines
        .filter_map(|l| row_values(l).filter(|v| !v.is_empty()))
        .map(|v| v.into_iter().skip(2).collect())
        .collect();
    if real.len() != imag.len() {
        r.warn_at(
            block.start_line,
            "dynamical matrix real/imaginary row counts differ; skipped",
        );
        return None;
    }
    let mut out = Vec::with_capacity(real.len());
    for (re_row, im_row) in real.iter().zip(&imag) {
        if re_row.len() != im_row.len() {
            r.warn_at(
                block.start_line,
                "dynamical matrix rows differ in length; skipped",
            );
            return None;
        }
        out.push(
            re_row
                .iter()
                .zip(im_row)
                .map(|(&re, &im)| Complex::new(re, im))
                .collect(),
        );
    }
    Some(out)
}

// ---------------------------------------------------------------------------
// Raman
// ---------------------------------------------------------------------------

/// Builder for one Raman mode while its rows are being read.
#[derive(Default)]
struct RamanMode {
    rows: Vec<ThreeVector>,
    depolarisation: Option<f64>,
    trace: Option<f64>,
    ii: Option<f64>,
    closed: bool,
}

impl RamanMode {
    /// Compute trace and invariant once the tensor block is closed by a `+  +` row.
    fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        let [[a00, a01, a02], [a10, a11, a12], [a20, a21, a22]] = match self.rows.as_slice() {
            [a, b, c] => [*a, *b, *c],
            _ => return,
        };
        self.trace = Some(a00 + a11 + a22);
        self.ii = Some(a00 * a11 + a00 * a22 + a11 * a22 - a01 * a10 - a02 * a20 - a12 * a21);
    }

    fn finish(self) -> Option<RamanReport> {
        let [a, b, c] = <[ThreeVector; 3]>::try_from(self.rows).ok()?;
        Some(RamanReport {
            tensor: [a, b, c],
            trace: self.trace,
            ii: self.ii,
            depolarisation: self.depolarisation,
        })
    }
}

/// `^ \+\s+\+` (the closing `+  +` row of a mode).
fn is_raman_separator(line: &str) -> bool {
    line.strip_prefix(" +")
        .and_then(|r| r.strip_prefix(char::is_whitespace))
        .is_some_and(|r| r.trim_start().starts_with('+'))
}

fn process_raman<R: BufRead>(block: &Block, r: &mut LineReader<R>) -> Vec<RamanReport> {
    let mut out = Vec::new();
    let mut cur: Option<RamanMode> = None;
    let mut lines = block.cursor();
    lines.next();
    for line in lines {
        if line.contains("Mode number") {
            if let Some(m) = cur.take() {
                flush_raman(m, &mut out, r, block.start_line);
            }
            cur = Some(RamanMode::default());
        } else if let Some(vals) = row_values(line).filter(|v| !v.is_empty()) {
            let Some(m) = cur.as_mut().filter(|m| !m.closed) else {
                continue;
            };
            match vals.as_slice() {
                [x, y, z, rest @ ..] => {
                    m.rows.push([*x, *y, *z]);
                    if let [d] = rest {
                        m.depolarisation = Some(*d);
                    }
                }
                _ => r.warn_at(
                    block.start_line,
                    format!("short Raman tensor row: {line:?}"),
                ),
            }
        } else if is_raman_separator(line) {
            if let Some(m) = cur.as_mut() {
                m.close();
            }
        }
    }
    if let Some(m) = cur {
        flush_raman(m, &mut out, r, block.start_line);
    }
    out
}

fn flush_raman<R: BufRead>(
    m: RamanMode,
    out: &mut Vec<RamanReport>,
    r: &mut LineReader<R>,
    line: usize,
) {
    match m.finish() {
        Some(report) => out.push(report),
        None => r.warn_at(line, "Raman mode without a 3x3 tensor skipped"),
    }
}

// ---------------------------------------------------------------------------
// Optical response
// ---------------------------------------------------------------------------

/// Numeric rows of 3 or 6 values (upstream `_process_3_6_matrix`). With `split`, a
/// 6-column table is split into its first and last three columns.
fn process_matrix<R: BufRead>(
    block: &Block,
    r: &mut LineReader<R>,
    split: bool,
) -> (Vec<Vec<f64>>, Option<Vec<Vec<f64>>>) {
    let rows: Vec<Vec<f64>> = block
        .iter()
        .filter_map(row_values)
        .filter(|v| matches!(v.len(), 3 | 6))
        .collect();
    if split {
        let Some(first) = rows.first() else {
            r.warn_at(block.start_line, "no matrix values found in optical block");
            return (Vec::new(), None);
        };
        if first.len() == 6 {
            let fst = rows
                .iter()
                .map(|v| v.iter().take(3).copied().collect())
                .collect();
            let snd = rows
                .iter()
                .map(|v| v.iter().skip(3).take(3).copied().collect())
                .collect();
            return (fst, Some(snd));
        }
    }
    (rows, None)
}

fn to_three_by_three<R: BufRead>(
    rows: Vec<Vec<f64>>,
    block: &Block,
    r: &mut LineReader<R>,
) -> Option<ThreeByThreeMatrix> {
    let converted = <[Vec<f64>; 3]>::try_from(rows).ok().and_then(|[a, b, c]| {
        Some([
            <[f64; 3]>::try_from(a).ok()?,
            <[f64; 3]>::try_from(b).ok()?,
            <[f64; 3]>::try_from(c).ok()?,
        ])
    });
    if converted.is_none() {
        r.warn_at(block.start_line, "optical matrix is not 3x3; skipped");
    }
    converted
}

// ---------------------------------------------------------------------------
// Atomic displacements, thermodynamics
// ---------------------------------------------------------------------------

/// `\s+T \s* SPEC \s+ INDEX \s* (6 numbers)`
fn parse_disp_line(line: &str) -> Option<(f64, AtomEntry<SixVector>)> {
    if !line.starts_with(char::is_whitespace) {
        return None;
    }
    let (t, rest) = split_tok(line)?;
    let temperature = parse_f64(t)?;
    let toks: Vec<&str> = rest.split_whitespace().collect();
    let idx_pos = toks.iter().position(|t| is_digits(t))?;
    let spec_toks = toks.get(..idx_pos)?;
    if spec_toks.is_empty() || parse_f64(spec_toks.first()?).is_some() {
        return None;
    }
    let species = spec_toks.join(" ");
    let index = parse_usize(toks.get(idx_pos)?)?;
    let values = floats_n::<6>(&toks.get(idx_pos + 1..)?.join(" "))?;
    Some((
        temperature,
        AtomEntry {
            species,
            index,
            value: values,
        },
    ))
}

fn process_atom_disp(block: &Block) -> Vec<TemperatureDisplacements> {
    let mut out: Vec<TemperatureDisplacements> = Vec::new();
    for line in block.iter() {
        let Some((temperature, entry)) = parse_disp_line(line) else {
            continue;
        };
        let group = match out.iter_mut().position(|g| g.temperature == temperature) {
            Some(i) => out.get_mut(i),
            None => {
                out.push(TemperatureDisplacements {
                    temperature,
                    atoms: Vec::new(),
                });
                out.last_mut()
            }
        };
        if let Some(group) = group {
            match group
                .atoms
                .iter_mut()
                .find(|a| a.species == entry.species && a.index == entry.index)
            {
                Some(existing) => existing.value = entry.value,
                None => group.atoms.push(entry),
            }
        }
    }
    out
}

/// `\s+ T E F S Cv` numeric row; the first five numeric tokens after leading space.
fn parse_thermo_row(line: &str) -> Option<[f64; 5]> {
    if !line.starts_with(char::is_whitespace) {
        return None;
    }
    floats_n::<5>(line)
}

fn process_thermodynamics<R: BufRead>(block: &Block, r: &mut LineReader<R>) -> Thermodynamics {
    let mut th = Thermodynamics::default();
    for line in block.iter() {
        if line.contains("Zero-point energy") {
            match floats_in(line).first() {
                Some(v) => th.zero_point_energy = Some(*v),
                None => r.warn_at(block.start_line, "zero-point energy has no value"),
            }
        }
        if let Some([t, e, f, s, cv]) = parse_thermo_row(line) {
            th.t.push(t);
            th.e.push(e);
            th.f.push(f);
            th.s.push(s);
            th.cv.push(cv);
        }
    }
    th
}

// ---------------------------------------------------------------------------
// TDDFT and band structure
// ---------------------------------------------------------------------------

/// `\s*\+\s*INT NUM NUM \s*(\w+)\s*\+TDDFT`
fn parse_tddft_line(line: &str) -> Option<TddftData> {
    let body = line.trim_start().strip_prefix('+')?;
    let (int_tok, rest) = split_tok(body)?;
    parse_i64(int_tok)?;
    let (e_tok, rest) = split_tok(rest)?;
    let energy = parse_f64(e_tok)?;
    let (err_tok, rest) = split_tok(rest)?;
    let error = parse_f64(err_tok)?;
    let rest = rest.trim_start();
    let ty_len = rest
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(rest.len());
    let (ty, after) = (rest.get(..ty_len)?, rest.get(ty_len..)?);
    if ty.is_empty() || !after.trim_start().starts_with("+TDDFT") {
        return None;
    }
    Some(TddftData {
        energy,
        error,
        r#type: ty.to_owned(),
    })
}

fn process_tddft(block: &Block) -> Vec<TddftData> {
    block.iter().filter_map(parse_tddft_line).collect()
}

/// `Spin=\s*INT\s*kpt=\s*INT\s*\(x y z\)\s*kpt-group=\s*INT`, searched anywhere.
fn parse_bs_header(line: &str) -> Option<(i64, [f64; 3], i64)> {
    let idx = line.find("Spin=")?;
    let s = line.get(idx + "Spin=".len()..)?;
    let (spin_tok, s) = split_tok(s)?;
    let spin = parse_i64(spin_tok)?;
    let s = s.trim_start().strip_prefix("kpt=")?;
    let (_kpt, s) = split_tok(s)?;
    let s = s.trim_start().strip_prefix('(')?;
    let (inside, s) = s.split_once(')')?;
    let k = floats_n::<3>(inside)?;
    let s = s.trim_start().strip_prefix("kpt-group=")?;
    let (grp_tok, _) = split_tok(s)?;
    Some((spin, k, parse_i64(grp_tok)?))
}

/// Upstream `labelled_floats(("band","energy"))` searched anywhere in the line.
fn parse_band_line(line: &str) -> Option<(i64, f64)> {
    let toks: Vec<&str> = line.split_whitespace().collect();
    toks.windows(2).find_map(|w| match w {
        [b, e] => Some((parse_i64(b)?, parse_f64(e)?)),
        _ => None,
    })
}

fn process_band_structure(block: &Block) -> Vec<BandStructure> {
    let mut out: Vec<BandStructure> = Vec::new();
    for line in block.iter() {
        if let Some((spin, [kx, ky, kz], kpgrp)) = parse_bs_header(line) {
            out.push(BandStructure {
                spin,
                kx,
                ky,
                kz,
                kpgrp,
                band: Vec::new(),
                energy: Vec::new(),
            });
        } else if let (Some((band, energy)), Some(cur)) = (parse_band_line(line), out.last_mut()) {
            cur.band.push(band);
            cur.energy.push(energy);
        }
    }
    out
}
