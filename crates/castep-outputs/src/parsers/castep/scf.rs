//! SCF sections of `.castep` files: SCF cycle tables, finite-basis-set correction
//! re-runs, wavefunction line minimisation, occupancies, energies, integrated spin
//! densities, autosolvation, molecular dipole and MODOS delta-SCF.

use std::collections::BTreeMap;
use std::io::BufRead;

use serde::{Deserialize, Serialize};

use super::block::Block;
use super::util::{banner_content, floats_in, is_border, normalise_key, numbers_in};
use super::{CastepFilters, Ctx};
use crate::error::ParseError;
use crate::num::{parse_f64, parse_usize};
use crate::reader::LineReader;
use crate::types::ThreeVector;

const DIPOLE_TITLE: &str = "D I P O L E   O F   M O L E C U L E   I N   S U P E R C E L L";
const AUTOSOLVATION_TITLE: &str = "AUTOSOLVATION CALCULATION RESULTS";
const WVFN_TITLE: &str = "WAVEFUNCTION LINE MINIMISATION";

/// SCF-related fields of one run, flattened into [`super::CastepRun`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct ScfSections {
    /// One table per SCF loop; each table is a list of cycles.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scf: Vec<Vec<ScfCycle>>,
    /// Tables from the finite-basis-set correction runs (all but the final one).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bsc_scf: Vec<Vec<ScfCycle>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bsc_energies: Option<Energies>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wvfn_line_min: Vec<WvfnLineMin>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub occupancies: Vec<Vec<Occupancy>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub energies: Option<Energies>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spin: Vec<SpinDensity>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modspin: Vec<SpinDensity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub autosolvation: Option<BTreeMap<String, f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub molecular_dipole: Option<DipoleTable>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta_scf: Option<DeltaScfReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dedlne: Option<f64>,
}

/// One line of an SCF table (`Initial` or an iteration number).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct ScfCycle {
    pub energy: f64,
    /// `None` for the `Initial` line (serialised as `null`).
    pub energy_gain: Option<f64>,
    pub fermi_energy: f64,
    pub time: f64,
    /// `Some(None)` when the density was not mixed in this cycle (serialised as `null`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub density_residual: Option<Option<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub constraint_energy: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dipole_corr_energy: Option<f64>,
    /// Diagnostics printed before this cycle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debug_info: Option<ScfDebugInfo>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct ScfDebugInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_bands: Option<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kinetic_eigenvalue: Vec<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub eigenvalue: Vec<Vec<EigenvalueChange>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub contributions: BTreeMap<String, f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct EigenvalueChange {
    pub initial: f64,
    pub r#final: f64,
    pub change: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct Occupancy {
    pub band: usize,
    pub eigenvalue: f64,
    pub occupancy: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct WvfnLineMin {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub init_energy: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub init_de_dstep: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gain: Vec<f64>,
}

/// Integrated (or modulus-integrated) spin density: a scalar, or `(Sx, Sy, Sz)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub enum SpinDensity {
    Scalar(f64),
    Vector(ThreeVector),
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct Energies {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub final_energy: Vec<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub final_basis_set_corrected: Vec<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub est_0k: Vec<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sedc_correction: Vec<f64>,
    /// Spelling kept from upstream (`disperson_corrected`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disperson_corrected: Vec<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub free_energy: Vec<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub solvation: Vec<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct DipoleTable {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_ionic: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_valence: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub centre_electronic: Option<ThreeVector>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub centre_positive: Option<ThreeVector>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dipole_magnitude: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dipole_direction: Option<ThreeVector>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct DeltaScfReport {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    pub states: Vec<DeltaScfState>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct DeltaScfState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub band: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spin: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pop: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

impl ScfSections {
    /// Try to recognise a section starting at `line`; if so consume it (reading
    /// further lines from `r` as needed) and return `Ok(true)`.
    pub(super) fn handle<R: BufRead>(
        &mut self,
        line: &str,
        r: &mut LineReader<R>,
        ctx: &Ctx,
    ) -> Result<bool, ParseError> {
        self.handle_line(line, r, ctx, false)
    }

    fn handle_line<R: BufRead>(
        &mut self,
        line: &str,
        r: &mut LineReader<R>,
        ctx: &Ctx,
        nested: bool,
    ) -> Result<bool, ParseError> {
        if line.contains("SCF loop") {
            if let Some(block) = Block::read_until(r, line, is_scf_border, 2, false)? {
                if ctx.wants(CastepFilters::SCF) {
                    self.scf.push(process_scf(&block));
                }
            }
            return Ok(true);
        }
        if is_wvfn_start(line) {
            if let Some(block) = Block::read_until(r, line, is_wvfn_end, 2, false)? {
                if ctx.wants(CastepFilters::SCF) {
                    self.wvfn_line_min.push(process_wvfn(&block));
                }
            }
            return Ok(true);
        }
        if is_occupancy_start(line) {
            let end = |l: &str| l.contains("Have a nice day.");
            if let Some(block) = Block::read_until(r, line, end, 1, false)? {
                if ctx.wants(CastepFilters::SCF) {
                    self.occupancies.push(process_occupancies(&block));
                }
            }
            return Ok(true);
        }
        if let Some(ncut) = cutoff_count(line) {
            if !nested && ctx.wants(CastepFilters::SCF) {
                self.absorb_basis_set_correction(ncut, r)?;
            }
            return Ok(true);
        }

        if line.starts_with("Final energy") {
            if let Some(v) = last_float(line) {
                self.energies_mut().final_energy.push(v);
            }
        } else if line.contains("Total energy corrected for finite basis set") {
            if let Some(v) = last_float(line) {
                self.energies_mut().final_basis_set_corrected.push(v);
            }
        } else if line.contains("0K energy (E-0.5TS)") {
            if let Some(v) = last_float(line) {
                self.energies_mut().est_0k.push(v);
            }
        } else if line.starts_with("(SEDC) Total Energy") {
            if let Some(v) = last_float(line) {
                self.energies_mut().sedc_correction.push(v);
            }
        } else if line.starts_with("Dispersion corrected final energy") {
            if let Some(v) = last_float(line) {
                self.energies_mut().disperson_corrected.push(v);
            }
        } else if is_free_energy_line(line) {
            if let Some(v) = last_float(line) {
                self.energies_mut().free_energy.push(v);
            }
        } else if line.starts_with(" Free energy of solvation") {
            if ctx.wants(CastepFilters::SOLVATION) {
                if let Some(v) = first_float(line) {
                    self.energies_mut().solvation.push(v);
                }
            }
        } else if let Some((modulus, value)) = parse_spin_line(line) {
            if ctx.wants(CastepFilters::SCF | CastepFilters::SPIN) {
                if modulus {
                    self.modspin.push(value);
                } else {
                    self.spin.push(value);
                }
            }
        } else if let Some(v) = dedlne_value(line) {
            self.dedlne = Some(v);
        } else if banner_content(line, '*') == Some(AUTOSOLVATION_TITLE) {
            let end = |l: &str| is_border(l, '*');
            if let Some(block) = Block::read_until(r, line, end, 1, false)? {
                if ctx.wants(CastepFilters::SOLVATION) {
                    self.autosolvation = Some(process_autosolvation(&block));
                }
            }
        } else if is_dipole_start(line) {
            let end = |l: &str| is_border(l, '=');
            if let Some(block) = Block::read_until(r, line, end, 1, false)? {
                if ctx.wants(CastepFilters::DIPOLE) {
                    self.molecular_dipole = Some(process_dipole(&block));
                }
            }
        } else if line.contains("Calculating MODOS weights") {
            let end = |l: &str| l.trim().is_empty();
            if let Some(block) = Block::read_until(r, line, end, 1, false)? {
                if ctx.wants(CastepFilters::DELTA_SCF) {
                    self.delta_scf = Some(process_delta(&block));
                }
            }
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    fn energies_mut(&mut self) -> &mut Energies {
        self.energies.get_or_insert_with(Energies::default)
    }

    /// Port of the `cut-off energies` branch: the lines between the marker and the
    /// `ncut` SCF tables are parsed as their own run, and only the final table and
    /// energies are kept as the top-level values.
    fn absorb_basis_set_correction<R: BufRead>(
        &mut self,
        ncut: usize,
        r: &mut LineReader<R>,
    ) -> Result<(), ParseError> {
        let _ = r.next_line()?;
        let Some(block) = Block::read_until(r, "", is_scf_border, ncut * 3, false)? else {
            return Ok(());
        };

        let text = block.lines.join("\n");
        let mut inner_r = LineReader::new(std::io::Cursor::new(text.into_bytes()));
        let mut inner = ScfSections::default();
        let ctx = Ctx {
            filters: CastepFilters::HIGH | CastepFilters::SCF,
        };
        let mut line = String::new();
        while let Some(l) = inner_r.next_line()? {
            line.clear();
            line.push_str(l);
            inner.handle_line(&line, &mut inner_r, &ctx, true)?;
        }
        for w in inner_r.take_warnings() {
            match w.line {
                Some(n) => r.warn_at(block.line_no(n.saturating_sub(1)), w.message),
                None => r.warn(w.message),
            }
        }

        let mut tables = std::mem::take(&mut inner.scf);
        if let Some(last) = tables.pop() {
            self.scf = vec![last];
            self.bsc_scf = tables;
        }
        if let Some(e) = inner.energies.take() {
            self.bsc_energies = Some(e);
        }
        if !inner.spin.is_empty() {
            self.spin = inner.spin;
        }
        if !inner.modspin.is_empty() {
            self.modspin = inner.modspin;
        }
        if !inner.occupancies.is_empty() {
            self.occupancies = inner.occupancies;
        }
        if !inner.wvfn_line_min.is_empty() {
            self.wvfn_line_min = inner.wvfn_line_min;
        }
        if inner.molecular_dipole.is_some() {
            self.molecular_dipole = inner.molecular_dipole;
        }
        if inner.delta_scf.is_some() {
            self.delta_scf = inner.delta_scf;
        }
        if inner.autosolvation.is_some() {
            self.autosolvation = inner.autosolvation;
        }
        if inner.dedlne.is_some() {
            self.dedlne = inner.dedlne;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Line recognisers
// ---------------------------------------------------------------------------

/// `^-+ <-- SCF`
fn is_scf_border(line: &str) -> bool {
    let rest = line.trim_start_matches('-');
    rest.len() < line.len() && rest.starts_with(" <-- SCF")
}

/// Content between `fill` borders, e.g. `+--- TITLE ---+` -> `TITLE`.
fn bordered_content<'a>(s: &'a str, fill: &[char]) -> Option<&'a str> {
    let t = s.trim();
    let lead = t.trim_start_matches(fill);
    let body = lead.trim_end_matches(fill);
    if lead.len() == t.len() || body.len() == lead.len() {
        return None;
    }
    Some(body.trim())
}

/// `^\s*[+-]+\s*<- line\s*$`
fn is_wvfn_end(line: &str) -> bool {
    line.trim()
        .strip_suffix("<- line")
        .map(str::trim)
        .is_some_and(|core| !core.is_empty() && core.chars().all(|c| c == '+' || c == '-'))
}

fn is_wvfn_start(line: &str) -> bool {
    line.trim()
        .strip_suffix("<- line")
        .and_then(|core| bordered_content(core, &['+', '-']))
        .is_some_and(|content| content == WVFN_TITLE)
}

/// `\s*\|\s*Occupancy\s*\|\s*<- occ` (searched, not anchored)
fn is_occupancy_start(line: &str) -> bool {
    const WORD: &str = "Occupancy";
    let Some(idx) = line.find(WORD) else {
        return false;
    };
    let before_ok = line.get(..idx).is_some_and(|b| b.trim_end().ends_with('|'));
    let after_ok = line
        .get(idx + WORD.len()..)
        .and_then(|a| a.trim_start().strip_prefix('|'))
        .is_some_and(|a| a.trim_start().starts_with("<- occ"));
    before_ok && after_ok
}

/// `with +(\d) +cut-off energies.` (searched) -> number of cut-off energies.
fn cutoff_count(line: &str) -> Option<usize> {
    let toks: Vec<&str> = line.split_whitespace().collect();
    toks.windows(4).find_map(|w| match w {
        ["with", n, "cut-off", e] if n.len() == 1 && e.starts_with("energies") => {
            n.parse::<usize>().ok()
        }
        _ => None,
    })
}

fn is_free_energy_line(line: &str) -> bool {
    let Some(after) = line.strip_prefix("Final free energy (E-TS)") else {
        return false;
    };
    let Some(after) = after.strip_prefix(' ') else {
        return false;
    };
    let Some(after) = after.trim_start().strip_prefix('=') else {
        return false;
    };
    after.strip_prefix(' ').is_some_and(|a| {
        a.trim_start()
            .starts_with(|c: char| c.is_ascii_digit() || matches!(c, '+' | '-' | '.'))
    })
}

/// The `D I P O L E   O F ...` title inside a `+ ... +` box.
fn is_dipole_start(line: &str) -> bool {
    line.trim()
        .strip_prefix('+')
        .and_then(|s| s.strip_suffix('+'))
        .is_some_and(|s| s.trim() == DIPOLE_TITLE)
}

/// `Integrated`/`2*Integrated` spin density lines: `(modulus, value)`.
fn parse_spin_line(line: &str) -> Option<(bool, SpinDensity)> {
    let (vector, rest) = match line.strip_prefix("2*") {
        Some(r) => (true, r),
        None => (false, line),
    };
    let rest = rest.strip_prefix("Integrated ")?;
    let rest = rest.strip_prefix('|').unwrap_or(rest);
    let rest = rest.strip_prefix("Spin Density")?;
    let rest = rest.strip_prefix('|').unwrap_or(rest);
    let (head, tail) = rest.split_once('=')?;
    if head.is_empty() {
        return None;
    }
    let tokens: Vec<&str> = tail.split_whitespace().collect();
    let value = if vector {
        let [a, b, c, ..] = tokens.as_slice() else {
            return None;
        };
        SpinDensity::Vector([parse_f64(a)?, parse_f64(b)?, parse_f64(c)?])
    } else {
        SpinDensity::Scalar(parse_f64(tokens.first()?)?)
    };
    Some((line.contains('|'), value))
}

/// `finite basis dEtot/dlog(Ecut) = <number>`
fn dedlne_value(line: &str) -> Option<f64> {
    const MARK: &str = "finite basis dEtot/dlog(Ecut) =";
    let idx = line.find(MARK)?;
    let rest = line.get(idx + MARK.len()..)?.trim_start();
    let tok: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | '.'))
        .collect();
    parse_f64(&tok)
}

fn first_float(line: &str) -> Option<f64> {
    floats_in(line).first().copied()
}

fn last_float(line: &str) -> Option<f64> {
    floats_in(line).last().copied()
}

// ---------------------------------------------------------------------------
// Block processors
// ---------------------------------------------------------------------------

/// `Initial|N  energy  [fermi]  [gain]  time` (anchored at the start of the line).
fn parse_scf_cycle(line: &str) -> Option<ScfCycle> {
    let mut toks = line.split_whitespace();
    let first = toks.next()?;
    if first != "Initial" && !first.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let nums: Vec<f64> = toks.map_while(parse_f64).collect();
    match nums.as_slice() {
        [energy, fermi, gain, time, ..] => Some(ScfCycle {
            energy: *energy,
            energy_gain: Some(*gain),
            fermi_energy: *fermi,
            time: *time,
            ..Default::default()
        }),
        [energy, fermi, time] => Some(ScfCycle {
            energy: *energy,
            energy_gain: None,
            fermi_energy: *fermi,
            time: *time,
            ..Default::default()
        }),
        _ => None,
    }
}

/// `eigenvalue  N init= x fin= y change= z`
fn parse_eigenvalue_change(line: &str) -> Option<EigenvalueChange> {
    let rest = line.strip_prefix("eigenvalue")?.trim_start();
    let after_digits = rest.trim_start_matches(|c: char| c.is_ascii_digit());
    if after_digits.len() == rest.len() || !after_digits.trim_start().starts_with("init=") {
        return None;
    }
    let nums = numbers_in(line);
    let [_, initial, fin, change, ..] = nums.as_slice() else {
        return None;
    };
    Some(EigenvalueChange {
        initial: parse_f64(initial)?,
        r#final: parse_f64(fin)?,
        change: parse_f64(change)?,
    })
}

/// `[+(]?key=? <value> eV` contribution lines inside an SCF table.
fn parse_contribution(line: &str) -> Option<(String, f64)> {
    let s = line
        .strip_prefix('+')
        .or_else(|| line.strip_prefix('('))
        .unwrap_or(line);
    let pos = s.find(" eV")?;
    let before = s.get(..pos)?;
    let tok_start = before
        .rfind(char::is_whitespace)
        .map(|i| i + 1)
        .unwrap_or(0);
    let value = parse_f64(before.get(tok_start..)?)?;
    let head = before.get(..tok_start)?.trim_end();
    let head = head.strip_suffix('=').unwrap_or(head).trim_end();
    let valid = !head.is_empty()
        && head
            .chars()
            .all(|c| matches!(c, '(' | ')' | '-' | ' ') || c.is_ascii_alphanumeric());
    if !valid {
        return None;
    }
    let key = normalise_key(head);
    let fixed = match key.as_str() {
        "apolar_corr_to_eigenvalue_sum" => Some("apolar_correction"),
        "hubbard_u_correction_to_eigenvalu" => Some("hubbard_u_correction"),
        "xc_correction_to_eigenvalue_sum" => Some("xc_correction"),
        _ => None,
    };
    Some((fixed.map_or(key, str::to_owned), value))
}

fn with_cycle(curr: &mut Option<ScfCycle>, f: impl FnOnce(&mut ScfCycle)) {
    if let Some(c) = curr.as_mut() {
        f(c);
    }
}

fn process_scf(block: &Block) -> Vec<ScfCycle> {
    let mut out = Vec::new();
    let mut curr: Option<ScfCycle> = None;
    let mut debug = ScfDebugInfo::default();
    let mut eig: Vec<EigenvalueChange> = Vec::new();

    for line in block.iter() {
        if let Some(mut cycle) = parse_scf_cycle(line) {
            out.extend(curr.take());
            if debug != ScfDebugInfo::default() {
                cycle.debug_info = Some(std::mem::take(&mut debug));
            }
            curr = Some(cycle);
        } else if line.contains("Density was not mixed") {
            with_cycle(&mut curr, |c| c.density_residual = Some(None));
        } else if line.contains("Norm of density") {
            if let Some(v) = first_float(line) {
                with_cycle(&mut curr, |c| c.density_residual = Some(Some(v)));
            }
        } else if line.contains("constraint energy") {
            let v = first_float(line);
            with_cycle(&mut curr, |c| c.constraint_energy = v);
        } else if line.contains("Correcting PBC dipole-dipole") {
            let v = first_float(line);
            with_cycle(&mut curr, |c| c.dipole_corr_energy = v);
        } else if line.contains("no. bands") {
            debug.no_bands = numbers_in(line).first().and_then(|t| parse_usize(t));
        } else if line.contains("Kinetic eigenvalue") {
            if let Some(v) = numbers_in(line).get(1).and_then(|t| parse_f64(t)) {
                debug.kinetic_eigenvalue.push(v);
            }
            eig.clear();
        } else if let Some(change) = parse_eigenvalue_change(line) {
            eig.push(change);
        } else if line.contains("Checking convergence criteria") {
            debug.eigenvalue.push(std::mem::take(&mut eig));
        } else if let Some((key, val)) = parse_contribution(line) {
            debug.contributions.insert(key, val);
        }
    }
    out.extend(curr);
    out
}

fn process_wvfn(block: &Block) -> WvfnLineMin {
    let mut out = WvfnLineMin::default();
    for line in block.iter() {
        if line.contains("initial") {
            if let [energy, de_dstep] = floats_in(line).as_slice() {
                out.init_energy = Some(*energy);
                out.init_de_dstep = Some(*de_dstep);
            }
        } else if line.trim_start().starts_with("| step") {
            out.steps = floats_in(line);
        } else if line.trim_start().starts_with("| gain") {
            out.gain = floats_in(line);
        }
    }
    out
}

fn process_occupancies(block: &Block) -> Vec<Occupancy> {
    block
        .iter()
        .filter_map(|line| {
            let nums = numbers_in(line);
            let [band, eigenvalue, occupancy] = nums.as_slice() else {
                return None;
            };
            Some(Occupancy {
                band: parse_usize(band)?,
                eigenvalue: parse_f64(eigenvalue)?,
                occupancy: parse_f64(occupancy)?,
            })
        })
        .collect()
}

fn process_autosolvation(block: &Block) -> BTreeMap<String, f64> {
    let mut out = BTreeMap::new();
    for line in block.iter() {
        if let Some((key, _)) = line.split_once('=') {
            if let Some(v) = first_float(line) {
                out.insert(normalise_key(key), v);
            }
        }
    }
    out
}

/// `Total <word>` value, the word being the first `\w+` after `Total`.
fn total_word(line: &str) -> Option<&str> {
    let idx = line.find("Total")?;
    let rest = line.get(idx + "Total".len()..)?.trim_start();
    let end = rest
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(rest.len());
    rest.get(..end).filter(|w| !w.is_empty())
}

fn process_dipole(block: &Block) -> DipoleTable {
    let mut out = DipoleTable::default();
    let mut lines = block.iter();
    while let Some(line) = lines.next() {
        if let Some(word) = total_word(line) {
            match word {
                "ionic" => out.total_ionic = first_float(line),
                "valence" => out.total_valence = first_float(line),
                _ => {}
            }
        } else if line.contains("Centre") {
            let value = lines
                .next()
                .and_then(|next| <[f64; 3]>::try_from(floats_in(next)).ok());
            if line.contains("elec") {
                out.centre_electronic = value;
            } else {
                out.centre_positive = value;
            }
        } else if line.contains("Magnitude") {
            out.dipole_magnitude = first_float(line);
        } else if line.contains("Direction") {
            out.dipole_direction = <[f64; 3]>::try_from(floats_in(line)).ok();
        }
    }
    out
}

fn process_delta(block: &Block) -> DeltaScfReport {
    let mut out = DeltaScfReport::default();
    for line in block.iter() {
        if line.starts_with("Taking band from") {
            out.file = line.split_whitespace().last().map(str::to_owned);
        } else if line.contains("MODOS state") {
            out.states.push(DeltaScfState::default());
        } else if line.contains("nr.") {
            let band = numbers_in(line).first().and_then(|t| parse_usize(t));
            if let Some(state) = out.states.last_mut() {
                state.band = band;
            }
        } else if line.contains("spin") {
            let spin = numbers_in(line).first().and_then(|t| parse_usize(t));
            if let Some(state) = out.states.last_mut() {
                state.spin = spin;
            }
        } else if line.contains("Population of state") {
            let nums = numbers_in(line);
            if let [band, spin, pop, ..] = nums.as_slice() {
                if let (Some(band), Some(spin), Some(pop)) =
                    (parse_usize(band), parse_usize(spin), parse_f64(pop))
                {
                    for state in out
                        .states
                        .iter_mut()
                        .filter(|s| matches_state(s, band, spin))
                    {
                        state.pop = Some(pop);
                    }
                }
            }
        } else if line.contains("Writing file") {
            let nums = numbers_in(line);
            if let [.., band, spin] = nums.as_slice() {
                if let (Some(band), Some(spin)) = (parse_usize(band), parse_usize(spin)) {
                    let file = line.split_whitespace().last().map(str::to_owned);
                    for state in out
                        .states
                        .iter_mut()
                        .filter(|s| matches_state(s, band, spin))
                    {
                        state.file = file.clone();
                    }
                }
            }
        }
    }
    out
}

fn matches_state(state: &DeltaScfState, band: usize, spin: usize) -> bool {
    state.band == Some(band) && state.spin == Some(spin)
}
