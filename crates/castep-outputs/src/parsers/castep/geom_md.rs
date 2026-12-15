//! Forces, stresses, MD steps, geometry optimisation and internal coordinates of a
//! `.castep` run. Ports the matching branches of upstream `parse_castep_file` and the
//! `_process_forces`, `_process_stresses`, `_process_md_block`,
//! `_process_final_config_block`, `_process_geom_table`,
//! `_process_internal_constraints` and `_process_deloc_*` helpers.

use std::collections::BTreeMap;
use std::io::{BufRead, Cursor as IoCursor};

use serde::{Deserialize, Serialize};

use super::block::{Block, Cursor};
use super::cell::CellInfo;
use super::cell::CellSections;
use super::scf::ScfSections;
use super::util::{
    find_atom_vec3, floats_in, is_blank, is_border, is_species_token, normalise_key,
    normalise_string, numbers_in,
};
use super::{CastepFilters, CastepRun, Ctx};
use crate::error::{ParseError, ParseOptions};
use crate::num::{parse_f64, parse_i64, parse_usize};
use crate::reader::LineReader;
use crate::types::{AtomEntry, AtomIndex, SixVector, ThreeVector};

/// Minimisers CASTEP reports during geometry optimisation (`MINIMISERS_RE`).
const MINIMISERS: [&str; 6] = ["BFGS", "LBFGS", "FIRE", "TPSD", "DMD", "DI"];

/// One value of a `forces` kind: an atom-keyed block, or a single vector (the
/// `com_force_removal` lines).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub enum ForceBlock {
    Atoms(Vec<AtomEntry<ThreeVector>>),
    Vector(ThreeVector),
}

/// Entry of a geometry-optimisation table: either a minimiser step row
/// (`lambda`, `fdelta`, `enthalpy`) or a convergence criterion row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub enum GeomTableEntry {
    Step {
        lambda: f64,
        fdelta: f64,
        enthalpy: f64,
    },
    Criterion {
        value: f64,
        tolerance: f64,
        converged: bool,
    },
}

/// A geometry-optimisation status table keyed by row name (`previous`, `f_max`, ...).
pub type GeomTable = BTreeMap<String, GeomTableEntry>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub enum ConstraintType {
    Bond,
    Angle,
    Torsion,
}

/// One row of the `INTERNAL CONSTRAINTS` table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct InternalConstraint {
    pub r#type: ConstraintType,
    /// Requested value; `None` once the constraint is satisfied.
    pub target: Option<f64>,
    pub current: f64,
    pub satisfied: bool,
    /// Constraint index mapped to its atom indices.
    pub constraints: BTreeMap<usize, Vec<i64>>,
}

/// Delocalised internal coordinates (generation table plus active-space summary).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct DelocalisedInternal {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub num_bonds: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub num_angles: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub num_dihedrals: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub num_internals: Option<usize>,
    /// Constraint number to primitive internal number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub constraint_mapping: Option<BTreeMap<usize, usize>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_space_size: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub num_dof: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub num_primitive_internals: Option<usize>,
}

/// Final configuration reported at the end of a geometry optimisation.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct FinalConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell: Option<CellInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub atoms: Option<Vec<AtomEntry<ThreeVector>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_bulk_modulus: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_enthalpy: Option<f64>,
}

impl FinalConfig {
    fn set(&mut self, key: &str, value: f64) {
        match key {
            "final_enthalpy" => self.final_enthalpy = Some(value),
            "final_bulk_modulus" => self.final_bulk_modulus = Some(value),
            _ => {}
        }
    }
}

/// Geometry optimisation: iterations (each a run-shaped step), trial steps and the final
/// configuration.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct GeomOpt {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_configuration: Option<FinalConfig>,
    /// The first entry holds the pre-optimisation snapshot (`enthalpy`, `forces`, ...).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub iterations: Vec<CastepRun>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trial: Vec<f64>,
}

/// Forces, stresses, MD and geometry-optimisation sections of a run, flattened into
/// [`CastepRun`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct GeomMdSections {
    /// Set when an MD step carried a memory estimate; the run loop moves it into
    /// [`HeaderSections::memory_estimate`](super::header::HeaderSections).
    #[serde(skip)]
    pub(super) memory_estimate_override:
        Option<Vec<std::collections::BTreeMap<String, super::header::MemoryEst>>>,
    /// Set when the geometry-optimisation snapshot was created; see
    /// [`GeomMdSections::take_snapshot_inputs`].
    #[serde(skip)]
    snapshot_pending: bool,
    /// One entry per MD step, each run-shaped.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub md: Vec<CastepRun>,
    /// Atom positions of an MD or geometry step. Upstream stores the step's
    /// `Fractional coordinates` under `positions` (not `initial_positions`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub positions: Option<Vec<AtomEntry<super::cell::InitialPosition>>>,
    /// Unit cell of an MD or geometry step. Upstream stores the step's `initial_cell`
    /// under `cell`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell: Option<CellInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hamilt_energy: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kinetic_energy: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub potential_energy: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_energy: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    /// Enthalpy printed in an `MD Data` block. Upstream uses the key `enthalpy`, which
    /// here is the geometry-optimisation list, so it is kept under its own name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub md_enthalpy: Option<f64>,
    /// Force kind (`non_descript`, `constrained`, `symmetrised`, ...) to its blocks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forces: Option<BTreeMap<String, Vec<ForceBlock>>>,
    /// Stress kind to its Voigt-ordered tensors.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stresses: Option<BTreeMap<String, Vec<SixVector>>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub enthalpy: Vec<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub minimisation: Vec<GeomTable>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geom_opt: Option<GeomOpt>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub internal_constraints: Vec<InternalConstraint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delocalised_internal: Option<DelocalisedInternal>,
}

impl GeomMdSections {
    /// Try to recognise a section starting at `line`; if so consume it (reading
    /// further lines from `r` as needed) and return `Ok(true)`.
    pub(super) fn handle<R: BufRead>(
        &mut self,
        line: &str,
        r: &mut LineReader<R>,
        ctx: &Ctx,
    ) -> Result<bool, ParseError> {
        if let Some(kind) = banner_kind(line, "forces") {
            let Some(block) = Block::read_until(r, line, |l| is_border(l, '*'), 1, false)? else {
                return Ok(true);
            };
            if ctx.wants(CastepFilters::FORCE) {
                let atoms = atom_force_rows(&block, r);
                self.forces
                    .get_or_insert_with(BTreeMap::new)
                    .entry(kind)
                    .or_default()
                    .push(ForceBlock::Atoms(atoms));
            }
            return Ok(true);
        }

        if line.contains("firstd_calculate: removing force on centre of mass") {
            let Some(block) = Block::read_until(r, line, is_blank, 1, false)? else {
                return Ok(true);
            };
            if ctx.wants(CastepFilters::FORCE) {
                let vals: Vec<f64> = block
                    .iter()
                    .filter(|l| l.starts_with(" dF"))
                    .filter_map(|l| numbers_in(l).first().and_then(|t| parse_f64(t)))
                    .collect();
                match ThreeVector::try_from(vals) {
                    Ok(v) => self
                        .forces
                        .get_or_insert_with(BTreeMap::new)
                        .entry("com_force_removal".to_owned())
                        .or_default()
                        .push(ForceBlock::Vector(v)),
                    Err(_) => r.warn_at(
                        block.start_line,
                        "centre-of-mass force block is not 3-vector",
                    ),
                }
            }
            return Ok(true);
        }

        if let Some(kind) = banner_kind(line, "stress tensor") {
            let Some(block) = Block::read_until(r, line, |l| is_border(l, '*'), 1, false)? else {
                return Ok(true);
            };
            if ctx.wants(CastepFilters::STRESS) {
                match stress_vector(&block) {
                    Some(v) => self
                        .stresses
                        .get_or_insert_with(BTreeMap::new)
                        .entry(kind)
                        .or_default()
                        .push(v),
                    None => r.warn_at(block.start_line, "stress tensor block is not 3x3"),
                }
            }
            return Ok(true);
        }

        if line.contains("Starting MD iteration") || line.contains("Starting MD") {
            let end: fn(&str) -> bool = if line.contains("Starting MD iteration") {
                md_iteration_end
            } else {
                |l| is_border(l, '=')
            };
            let Some(block) = Block::read_until(r, line, end, 1, false)? else {
                return Ok(true);
            };
            if ctx.wants(CastepFilters::MD) {
                let mut step = parse_step(r, &block)?;
                if !step.header.memory_estimate.is_empty() {
                    // Upstream replaces (not appends to) the run's memory estimate with the
                    // one found inside the MD step.
                    self.memory_estimate_override =
                        Some(std::mem::take(&mut step.header.memory_estimate));
                }
                self.md.push(step);
            }
            return Ok(true);
        }

        if is_md_data_header(line) {
            let Some(block) = Block::read_until(r, line, |l| is_border(l, 'x'), 1, false)? else {
                return Ok(true);
            };
            if ctx.wants(CastepFilters::MD | CastepFilters::MD_SUMMARY) {
                for l in block.iter() {
                    for (key, value) in md_data_values(l) {
                        self.set_md_value(&key, value);
                    }
                }
            }
            return Ok(true);
        }

        if line.contains("Final Configuration") {
            let Some(block) = Block::read_until(r, line, is_min_final, 1, false)? else {
                return Ok(true);
            };
            if ctx.wants(CastepFilters::GEOM_OPT | CastepFilters::FINAL_CONFIG) {
                let cfg = final_config(&block, r);
                self.geom_opt
                    .get_or_insert_with(GeomOpt::default)
                    .final_configuration = Some(cfg);
            }
            return Ok(true);
        }

        if starts_iteration(line) {
            let Some(block) = Block::read_until(r, line, is_iteration_end, 2, false)? else {
                return Ok(true);
            };
            if ctx.wants(CastepFilters::GEOM_OPT) {
                let opt = self.geom_opt.get_or_insert_with(GeomOpt::default);
                if opt.iterations.is_empty() {
                    opt.iterations.push(CastepRun {
                        geom_md: GeomMdSections {
                            enthalpy: std::mem::take(&mut self.enthalpy),
                            forces: self.forces.take(),
                            stresses: self.stresses.take(),
                            minimisation: std::mem::take(&mut self.minimisation),
                            ..Default::default()
                        },
                        ..Default::default()
                    });
                    self.snapshot_pending = true;
                }
                let step = parse_step(r, &block)?;
                opt.iterations.push(step);
            }
            return Ok(true);
        }

        if is_finished_iteration(line) {
            if ctx.wants(CastepFilters::GEOM_OPT) {
                self.geom_opt.get_or_insert_with(GeomOpt::default);
                match numbers_in(line).last().and_then(|t| parse_f64(t)) {
                    Some(h) => self.enthalpy.push(h),
                    None => r.warn("geometry optimisation enthalpy not found"),
                }
            }
            return Ok(true);
        }

        if let Some(lambda) = trial_guess(line) {
            self.geom_opt
                .get_or_insert_with(GeomOpt::default)
                .trial
                .push(lambda);
            return Ok(true);
        }

        if let Some((key, value)) = minimiser_value(line, true) {
            if ctx.wants(CastepFilters::GEOM_OPT) {
                self.geom_opt
                    .get_or_insert_with(GeomOpt::default)
                    .final_configuration
                    .get_or_insert_with(FinalConfig::default)
                    .set(&key, value);
            }
            return Ok(true);
        }

        if is_geom_table_start(line) {
            let Some(block) = Block::read_until(r, line, is_table_border, 2, false)? else {
                return Ok(true);
            };
            if ctx.wants(CastepFilters::GEOM_OPT) {
                self.minimisation.push(geom_table(&block));
            }
            return Ok(true);
        }

        if line.contains("INTERNAL CONSTRAINTS") {
            let Some(block) = Block::read_until(r, line, is_blank, 2, false)? else {
                return Ok(true);
            };
            if ctx.wants(CastepFilters::GEOM_OPT) {
                self.internal_constraints = internal_constraints(&block, r);
            }
            return Ok(true);
        }

        if line.contains("Message: Generating deloc") {
            let Some(block) = Block::read_until(
                r,
                line,
                |l| l.contains("Message: Generation of deloc"),
                1,
                false,
            )?
            else {
                return Ok(true);
            };
            if ctx.wants(CastepFilters::GEOM_OPT) {
                let d = self
                    .delocalised_internal
                    .get_or_insert_with(Default::default);
                deloc_table(&block, d, r);
            }
            return Ok(true);
        }

        if line.contains("The size of active space") {
            let Some(block) = Block::read_until(r, line, is_blank, 1, false)? else {
                return Ok(true);
            };
            if ctx.wants(CastepFilters::GEOM_OPT) {
                let d = self
                    .delocalised_internal
                    .get_or_insert_with(Default::default);
                active_space(&block, d, r);
            }
            return Ok(true);
        }

        Ok(false)
    }

    /// Completes the geometry-optimisation snapshot (iteration 0) with the run-level data
    /// that precedes the optimisation. Upstream moves `scf` out of the run, and copies
    /// `initial_cell` (as `cell`) and `initial_positions` (as `positions`), which the run
    /// keeps. Called by the run loop after each line; a no-op unless a snapshot was just
    /// created.
    pub(super) fn take_snapshot_inputs(&mut self, scf: &mut ScfSections, cell: &CellSections) {
        if !std::mem::take(&mut self.snapshot_pending) {
            return;
        }
        let Some(first) = self
            .geom_opt
            .as_mut()
            .and_then(|opt| opt.iterations.first_mut())
        else {
            return;
        };
        first.scf.scf = std::mem::take(&mut scf.scf);
        first.geom_md.cell = cell.initial_cell.clone();
        first.geom_md.positions = cell.initial_positions.clone();
    }

    fn set_md_value(&mut self, key: &str, value: f64) {
        let slot = match key {
            "time" => &mut self.time,
            "hamilt_energy" => &mut self.hamilt_energy,
            "kinetic_energy" => &mut self.kinetic_energy,
            "potential_energy" => &mut self.potential_energy,
            "total_energy" => &mut self.total_energy,
            "temperature" => &mut self.temperature,
            "enthalpy" => &mut self.md_enthalpy,
            _ => return,
        };
        *slot = Some(value);
    }
}

/// Parse one step (MD iteration or geometry-optimisation iteration) as a run. The first
/// line of `block` is the start marker and is not re-parsed.
///
/// Upstream parses the step with the default filters and takes the single run it yields.
fn parse_step<R: BufRead>(r: &mut LineReader<R>, block: &Block) -> Result<CastepRun, ParseError> {
    let body: Vec<&str> = block.iter().skip(1).collect();
    let text = body.join("\n");
    let opts = ParseOptions {
        filters: Some(CastepFilters::HIGH),
        ..Default::default()
    };
    let out = super::parse_castep_reader(IoCursor::new(text.as_bytes()), &opts)?;
    for w in out.warnings {
        r.warn_at(block.line_no(w.line.unwrap_or(1)), w.message);
    }
    let mut step = out.data.into_iter().next().unwrap_or_default();
    step.geom_md.positions = step.cell.initial_positions.take();
    step.geom_md.cell = step.cell.initial_cell.take();
    Ok(step)
}

/// `*  <word>  *` banner (`([a-zA-Z ]*)<word>` between star borders), case-insensitive.
/// Returns the normalised prefix (`non_descript` when empty).
fn banner_kind(line: &str, word: &str) -> Option<String> {
    let t = line.trim();
    if !t.starts_with('*') {
        return None;
    }
    let body = t.trim_start_matches('*').trim_start();
    let head = body.trim_end();
    let stripped = head.trim_end_matches('*');
    if stripped.len() == head.len() {
        return None;
    }
    let stripped = stripped.trim_end();
    let idx = stripped.len().checked_sub(word.len())?;
    let prefix = stripped.get(..idx)?;
    let tail = stripped.get(idx..)?;
    if !tail.eq_ignore_ascii_case(word) {
        return None;
    }
    if !prefix.chars().all(|c| c.is_ascii_alphabetic() || c == ' ') {
        return None;
    }
    let kind = normalise_key(prefix);
    Some(if kind.is_empty() {
        "non_descript".to_owned()
    } else {
        kind
    })
}

/// Parse `<Species> [label] <index> <x> <y> <z>` (ignoring `(...)` annotations). Returns
/// the atom and, if the coordinates are malformed, `None` for them.
fn atom_force_row(line: &str) -> Option<(AtomIndex, Option<ThreeVector>)> {
    let toks: Vec<&str> = line.split_whitespace().filter(|t| *t != "*").collect();
    let species_tok = toks.first()?;
    if !is_species_token(species_tok) {
        return None;
    }
    let (species, idx_pos) = match toks.get(1) {
        Some(t) if t.starts_with('[') && t.ends_with(']') => (format!("{species_tok} {t}"), 2),
        _ => ((*species_tok).to_owned(), 1),
    };
    let index = toks.get(idx_pos)?.parse::<usize>().ok()?;

    let mut vals: Vec<Option<f64>> = Vec::with_capacity(3);
    for tok in toks.iter().skip(idx_pos + 1) {
        let Some(num) = tok.split('(').next().filter(|n| !n.is_empty()) else {
            continue;
        };
        vals.push(parse_f64(num));
        if vals.len() == 3 {
            break;
        }
    }
    match vals.as_slice() {
        [Some(x), Some(y), Some(z)] => Some((AtomIndex::new(species, index), Some([*x, *y, *z]))),
        [_, _, _] => Some((AtomIndex::new(species, index), None)),
        _ => None,
    }
}

fn atom_force_rows<R: BufRead>(
    block: &Block,
    r: &mut LineReader<R>,
) -> Vec<AtomEntry<ThreeVector>> {
    let mut out = Vec::new();
    for (i, l) in block.lines.iter().enumerate().skip(1) {
        match atom_force_row(l) {
            Some((atom, Some(v))) => out.push(AtomEntry::new(atom, v)),
            Some((atom, None)) => r.warn_at(
                block.line_no(i),
                format!("malformed force for {} {}", atom.species, atom.index),
            ),
            None => {}
        }
    }
    out
}

/// Voigt stress from a `Stress Tensor` block: upper-triangle rows `x`, `y`, `z`.
fn stress_vector(block: &Block) -> Option<SixVector> {
    let mut acc = Vec::with_capacity(6);
    for line in block.iter().skip(1) {
        let nums = floats_in(line);
        let skip = if line.contains("*  x") {
            0
        } else if line.contains("*  y") {
            1
        } else if line.contains("*  z") {
            2
        } else {
            continue;
        };
        acc.extend(nums.get(skip..).unwrap_or(&[]));
    }
    SixVector::try_from(acc).ok()
}

/// Key/value pairs of an `x  <Key>:  <number>` line inside an `MD Data` box.
fn md_data_values(line: &str) -> Vec<(String, f64)> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(pos) = rest.find('x') {
        let Some(after) = rest.get(pos + 1..) else {
            break;
        };
        rest = after;
        if !after.starts_with(char::is_whitespace) {
            continue;
        }
        let after = after.trim_start();
        let key_len = after
            .bytes()
            .take_while(|b| b.is_ascii_alphabetic() || *b == b' ')
            .count();
        let Some(key) = after.get(..key_len) else {
            continue;
        };
        let starts_alpha = key.starts_with(|c: char| c.is_ascii_alphabetic());
        let Some(tail) = after.get(key_len..).and_then(|t| t.strip_prefix(':')) else {
            continue;
        };
        if !starts_alpha || key_len < 2 {
            continue;
        }
        let tok = tail.split_whitespace().next().unwrap_or("");
        if let Some(v) = tok.contains('.').then(|| parse_f64(tok)).flatten() {
            out.push((normalise_key(key), v));
        }
    }
    out
}

fn is_md_data_header(line: &str) -> bool {
    line.trim()
        .strip_prefix('x')
        .and_then(|s| s.strip_suffix('x'))
        .map(str::trim)
        == Some("MD Data:")
}

fn md_iteration_end(line: &str) -> bool {
    line.contains("finished MD iteration") || line.ends_with("Finished MD")
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| s.get(prefix.len()..))
        .flatten()
}

/// `^\s*<MIN>:\s*Final ... = value` (`require_final`) or `^\s*<MIN>:<key>=value`, both
/// case-insensitive. Returns the normalised key and value.
fn minimiser_value(line: &str, require_final: bool) -> Option<(String, f64)> {
    if !line.contains(':') {
        return None;
    }
    let t = line.trim_start();
    let rest = MINIMISERS
        .iter()
        .find_map(|m| strip_prefix_ci(t, m))?
        .strip_prefix(':')?
        .trim_start();
    let (key, after) = rest.split_once('=')?;
    if require_final && strip_prefix_ci(key.trim_start(), "final ").is_none() {
        return None;
    }
    let tok = after.split_whitespace().next()?;
    Some((normalise_key(key), parse_f64(tok)?))
}

fn is_min_final(line: &str) -> bool {
    MINIMISERS.iter().any(|m| {
        line.match_indices(m).any(|(i, _)| {
            line.get(i + m.len()..)
                .is_some_and(|rest| rest.trim_start().starts_with(": Final"))
        })
    })
}

/// `Starting <MIN> iteration <n> ...` (search semantics).
fn starts_iteration(line: &str) -> bool {
    let Some(pos) = line.find("Starting ") else {
        return false;
    };
    let Some(rest) = line.get(pos + "Starting ".len()..) else {
        return false;
    };
    MINIMISERS.iter().any(|m| {
        rest.strip_prefix(m)
            .and_then(|r| r.strip_prefix(" iteration"))
            .is_some_and(|r| {
                let r = r.trim_start();
                let digits = r.trim_start_matches(|c: char| c.is_ascii_digit());
                digits.len() < r.len() && digits.trim_start().starts_with("...")
            })
    })
}

fn is_iteration_end(line: &str) -> bool {
    let is_eq = !line.is_empty() && line.bytes().all(|b| b == b'=');
    is_eq || is_finished_min(line)
}

/// `^\s*Finished\s+<MIN>\s*$`.
fn is_finished_min(line: &str) -> bool {
    let t = line.trim();
    t.strip_prefix("Finished")
        .filter(|r| r.starts_with(char::is_whitespace))
        .is_some_and(|r| MINIMISERS.contains(&r.trim()))
}

/// `BFGS: finished iteration <n> with enthalpy` (search semantics).
fn is_finished_iteration(line: &str) -> bool {
    const MARK: &str = ": finished iteration";
    let Some(pos) = line.find(MARK) else {
        return false;
    };
    let minim_ok = MINIMISERS
        .iter()
        .any(|m| line.get(..pos).is_some_and(|h| h.ends_with(m)));
    let Some(rest) = line.get(pos + MARK.len()..) else {
        return false;
    };
    let rest = rest.trim_start();
    let digits = rest.trim_start_matches(|c: char| c.is_ascii_digit());
    minim_ok && digits.len() < rest.len() && digits.trim_start().starts_with("with enthalpy")
}

/// `(lambda=  1.000000)` after `trial guess`.
fn trial_guess(line: &str) -> Option<f64> {
    const MARK: &str = "trial guess (lambda=";
    let i = line.find(MARK)?;
    let rest = line.get(i + MARK.len()..)?;
    let (num, _) = rest.split_once(')')?;
    parse_f64(num)
}

/// `<-- MIN` or `<-- min MIN` at the end of a line.
fn is_geom_table_start(line: &str) -> bool {
    MINIMISERS
        .iter()
        .any(|m| line.ends_with(&format!("<-- {m}")) || line.ends_with(&format!("<-- min {m}")))
}

/// A table border: `+` followed by at least four `-+` groups.
fn is_table_border(line: &str) -> bool {
    let b = line.as_bytes();
    (0..b.len()).any(|i| {
        if b.get(i) != Some(&b'+') {
            return false;
        }
        let mut j = i + 1;
        let mut groups = 0;
        loop {
            let start = j;
            while b.get(j) == Some(&b'-') {
                j += 1;
            }
            if j == start || b.get(j) != Some(&b'+') {
                break;
            }
            groups += 1;
            j += 1;
        }
        groups >= 4
    })
}

/// Geometry-optimisation table rows: `| <step> | lambda | fdelta | enthalpy |` (step
/// rows) or `| <parameter> | value | tolerance | units | Yes/No |` (criteria rows).
fn geom_table(block: &Block) -> GeomTable {
    let mut out = GeomTable::new();
    for line in block.iter() {
        let parts: Vec<&str> = line.split('|').collect();
        if parts.first().is_some_and(|p| !p.trim().is_empty()) {
            continue;
        }
        if let [_, step, lambda, fdelta, enthalpy, _, ..] = parts.as_slice() {
            let step = step.trim();
            if let (false, Some(lambda), Some(fdelta), Some(enthalpy)) = (
                step.is_empty(),
                parse_f64(lambda),
                parse_f64(fdelta),
                parse_f64(enthalpy),
            ) {
                out.insert(
                    normalise_string(step),
                    GeomTableEntry::Step {
                        lambda,
                        fdelta,
                        enthalpy,
                    },
                );
                continue;
            }
        }
        let n = parts.len();
        if n < 7 {
            continue;
        }
        let (Some(value), Some(tolerance)) = (
            parts.get(n - 5).and_then(|v| parse_f64(v)),
            parts.get(n - 4).and_then(|t| parse_f64(t)),
        ) else {
            continue;
        };
        let converged = match parts.get(n - 2).map(|c| c.trim()) {
            Some("Yes") => true,
            Some("No") => false,
            _ => continue,
        };
        let param = parts.get(1..n - 5).map(|p| p.join("|")).unwrap_or_default();
        let param = param.trim();
        if param.is_empty() || param.contains(char::is_whitespace) {
            continue;
        }
        out.insert(
            normalise_key(param),
            GeomTableEntry::Criterion {
                value,
                tolerance,
                converged,
            },
        );
    }
    out
}

fn final_config<R: BufRead>(block: &Block, r: &mut LineReader<R>) -> FinalConfig {
    let mut cfg = FinalConfig::default();
    let mut cur = block.cursor();
    while let Some(line) = cur.next() {
        if line.contains("Unit Cell") {
            let (inner, closed) = collect_until(&mut cur, is_blank, 3);
            if !closed {
                r.warn_at(block.line_no(0), "truncated final configuration unit cell");
            }
            cfg.cell = Some(unit_cell(&inner));
        } else if line.trim() == "Cell Contents" {
            let (inner, closed) = collect_until(&mut cur, |l| is_border(l, 'x'), 2);
            if !closed {
                r.warn_at(
                    block.line_no(0),
                    "truncated final configuration cell contents",
                );
            }
            let atoms = inner
                .iter()
                .filter_map(|l| find_atom_vec3(l))
                .map(|(sp, idx, v)| AtomEntry {
                    species: sp.to_owned(),
                    index: idx,
                    value: v,
                })
                .collect();
            cfg.atoms = Some(atoms);
        } else if let Some((key, value)) = minimiser_value(line, false) {
            cfg.set(&key, value);
        }
    }
    cfg
}

/// Collect lines until `end` has matched `n_end` times (the matching line included).
fn collect_until<'a>(
    cur: &mut Cursor<'a>,
    end: impl Fn(&str) -> bool,
    n_end: usize,
) -> (Vec<&'a str>, bool) {
    let mut out = Vec::new();
    let mut found = 0;
    for line in cur.by_ref() {
        out.push(line);
        if end(line) {
            found += 1;
            if found >= n_end {
                return (out, true);
            }
        }
    }
    (out, false)
}

fn unit_cell(lines: &[&str]) -> CellInfo {
    let mut cell = CellInfo::default();
    let mut props = Vec::new();
    for line in lines {
        let nums = floats_in(line);
        match nums.as_slice() {
            [a, b, c, d, e, f] => {
                cell.real_lattice.push([*a, *b, *c]);
                cell.recip_lattice.push([*d, *e, *f]);
            }
            [a, b] => {
                if ["alpha", "beta", "gamma"]
                    .iter()
                    .any(|ang| line.contains(ang))
                {
                    cell.lattice_parameters.push(*a);
                    cell.cell_angles.push(*b);
                } else {
                    props.push(*a);
                }
            }
            _ => {}
        }
    }
    cell.volume = props.first().copied();
    cell.density_amu = props.get(1).copied();
    cell.density_g = props.get(2).copied();
    cell
}

/// `INTERNAL CONSTRAINTS` table: three header lines, then one row per constraint.
fn internal_constraints<R: BufRead>(
    block: &Block,
    r: &mut LineReader<R>,
) -> Vec<InternalConstraint> {
    let mut out = Vec::new();
    for (i, line) in block.lines.iter().enumerate().skip(3) {
        let toks: Vec<&str> = line.split_whitespace().collect();
        if toks.is_empty() {
            continue;
        }
        let line_no = block.line_no(i);
        let [_, ty, target, current, defs @ ..] = toks.as_slice() else {
            r.warn_at(line_no, "malformed internal constraint row");
            continue;
        };
        let r#type = match *ty {
            "Bond" => ConstraintType::Bond,
            "Angle" => ConstraintType::Angle,
            "Torsion" => ConstraintType::Torsion,
            other => {
                r.warn_at(line_no, format!("unknown internal constraint type {other}"));
                continue;
            }
        };
        let satisfied = *current == "Satisfied";
        let parsed = if satisfied {
            parse_f64(target).map(|c| (None, c))
        } else {
            parse_f64(target)
                .zip(parse_f64(current))
                .map(|(t, c)| (Some(t), c))
        };
        let Some((target, current)) = parsed else {
            r.warn_at(line_no, "malformed internal constraint values");
            continue;
        };

        let mut constraints = BTreeMap::new();
        for piece in defs.join(" ").split(')') {
            let nums = numbers_in(piece);
            let Some((first, rest)) = nums.split_first() else {
                continue;
            };
            let key = parse_usize(first);
            let vals: Option<Vec<i64>> = rest.iter().map(|v| parse_i64(v)).collect();
            match (key, vals) {
                (Some(key), Some(vals)) => {
                    constraints.insert(key, vals);
                }
                _ => r.warn_at(line_no, "malformed internal constraint definition"),
            }
        }
        out.push(InternalConstraint {
            r#type,
            target,
            current,
            satisfied,
            constraints,
        });
    }
    out
}

/// `Message: Generating deloc...` table: primitive counts and constraint mapping.
fn deloc_table<R: BufRead>(block: &Block, d: &mut DelocalisedInternal, r: &mut LineReader<R>) {
    d.constraint_mapping = Some(BTreeMap::new());
    for (i, line) in block.lines.iter().enumerate() {
        if line.starts_with(" constraint") {
            let nums = numbers_in(line);
            match nums.as_slice() {
                [k, v] => match (parse_usize(k), parse_usize(v)) {
                    (Some(k), Some(v)) => {
                        if let Some(map) = d.constraint_mapping.as_mut() {
                            map.insert(k, v);
                        }
                    }
                    _ => r.warn_at(block.line_no(i), "malformed constraint mapping"),
                },
                _ => r.warn_at(block.line_no(i), "malformed constraint mapping"),
            }
        } else if line.starts_with("Total number of primitive") {
            let toks: Vec<&str> = line.split_whitespace().collect();
            let (Some(kind), Some(val)) = (toks.get(4), toks.get(5)) else {
                r.warn_at(block.line_no(i), "malformed primitive count");
                continue;
            };
            let Some(val) = parse_usize(val) else {
                r.warn_at(block.line_no(i), "malformed primitive count");
                continue;
            };
            match kind.trim_end_matches(':') {
                "bonds" => d.num_bonds = Some(val),
                "angles" => d.num_angles = Some(val),
                "dihedrals" => d.num_dihedrals = Some(val),
                "internals" => d.num_internals = Some(val),
                _ => {}
            }
        }
    }
}

/// `The size of active space` summary: the first number on each matching line.
fn active_space<R: BufRead>(block: &Block, d: &mut DelocalisedInternal, r: &mut LineReader<R>) {
    for (i, line) in block.lines.iter().enumerate() {
        let first = numbers_in(line).first().and_then(|t| parse_usize(t));
        let slot = if line.contains("active space") {
            &mut d.active_space_size
        } else if line.contains("degrees") {
            &mut d.num_dof
        } else if line.contains("primitive") {
            &mut d.num_primitive_internals
        } else {
            continue;
        };
        match first {
            Some(v) => *slot = Some(v),
            None => r.warn_at(block.line_no(i), "active space line has no number"),
        }
    }
}
