//! Cell sections of `.castep` files: unit cell, symmetry and constraints, initial
//! structure and velocities, species properties, pseudopotentials, pair potentials,
//! DFT-D parameters, k-points and applied field.

use std::collections::BTreeMap;
use std::io::BufRead;

use serde::{Deserialize, Serialize};

use super::block::Block;
use super::util::{
    find_atom_vec3, is_blank, is_border, is_species_token, normalise_key, normalise_string,
    numbers_in,
};
use super::{CastepFilters, Ctx};
use crate::error::ParseError;
use crate::num::{parse_f64, parse_i64};
use crate::reader::LineReader;
use crate::types::{AtomEntry, AtomIndex, ThreeByThreeMatrix, ThreeVector};

const SHELLS: [&str; 4] = ["s", "p", "d", "f"];
const PROJ_TYPES: &str = "UNGHLP";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct CellSections {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quantisation_axis: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub species_properties: BTreeMap<String, SpeciesProperties>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pspot_detail: Vec<PSPotReport>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pspot_debug: Vec<PSPotDebug>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pair_params: Vec<PairParams>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dftd: Option<Dftd>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_cell: Option<CellInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symmetries: Option<SymmetryReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub constraints: Option<ConstraintsReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reactant: Option<Vec<AtomEntry<ThreeVector>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub product: Option<Vec<AtomEntry<ThreeVector>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_positions: Option<Vec<AtomEntry<InitialPosition>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<Vec<AtomEntry<String>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supercell: Option<ThreeByThreeMatrix>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_velocities: Option<Vec<AtomEntry<ThreeVector>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_spins: Option<Vec<AtomEntry<InitialSpin>>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub target_stress: Vec<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dedlne: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub k_points: Option<KPoints>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied_field: Option<Vec<f64>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct SpeciesProperties {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pseudo_atomic_energy: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mass: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub electric_quadrupole_moment: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pseudopot: Option<Pseudopot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charge_spilling: Option<Vec<f64>>,
}

/// A pseudopotential reference: either a file name or a parsed on-the-fly string.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub enum Pseudopot {
    File(String),
    Otfg(Box<PSPotStrInfo>),
}

/// Components of an on-the-fly generated pseudopotential string (`3|1.8|...|30U:40:31:32`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct PSPotStrInfo {
    pub print: bool,
    pub poly_fit: bool,
    pub beta_functions: Vec<BetaFunction>,
    pub string: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adjustment: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub testing: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flags: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_energy: Option<f64>,
    pub local_channel: f64,
    pub core_radius: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beta_radius: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r_inner: Option<f64>,
    pub coarse: f64,
    pub medium: f64,
    pub fine: f64,
    pub beta_function_string: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct BetaFunction {
    pub orbital: i64,
    pub shell: String,
    pub shell_ind: i64,
    pub projectors: Vec<Projector>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct Projector {
    pub r#type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beta_rc: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beta_e: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beta_delta: Option<f64>,
}

/// One `Pseudopotential Report` table.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct PSPotReport {
    pub reference_electronic_structure: Vec<PSPotOrbital>,
    pub pseudopotential_definition: Vec<PSPotDefinition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ionic_charge: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level_of_theory: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solver: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<PSPotStrInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub augmentation_charge_rinner: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partial_core_correction: Option<Vec<f64>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct PSPotOrbital {
    pub orb: String,
    pub occupation: f64,
    pub energy: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct PSPotDefinition {
    pub beta: PSPotBeta,
    pub l: i64,
    pub j: Option<i64>,
    pub e: f64,
    /// Upstream key `Rc`.
    pub rc: f64,
    pub scheme: String,
    pub norm: i64,
}

/// Beta index (`1`, `2`, ...) or the `loc` channel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub enum PSPotBeta {
    Index(i64),
    Loc(String),
}

/// One `AE`/`PS` eigenvalue line from the pseudopotential debug output.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct PSPotDebug {
    pub r#type: String,
    pub nl: i64,
    pub eigenvalue: f64,
}

/// Pair potential parameters for one `PairParams` block: potential type -> label ->
/// value. A label maps either to a single number (global parameters) or to values per
/// species tuple, keyed `"H_He"` (or `"H"` for one-species labels).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct PairParams(pub BTreeMap<String, BTreeMap<String, PairParamValue>>);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub enum PairParamValue {
    Scalar(f64),
    Species(BTreeMap<String, f64>),
}

/// DFT-D dispersion block. `fields` holds the `key : value` lines (keys normalised),
/// `species` the per-element C6/R0 table.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct Dftd {
    #[serde(flatten)]
    pub fields: BTreeMap<String, DftdValue>,
    pub species: BTreeMap<String, DftdSpecies>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub enum DftdValue {
    Number(f64),
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct DftdSpecies {
    pub c6: f64,
    pub r0: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct CellInfo {
    pub real_lattice: Vec<ThreeVector>,
    pub recip_lattice: Vec<ThreeVector>,
    pub lattice_parameters: Vec<f64>,
    pub cell_angles: Vec<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub density_amu: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub density_g: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct SymmetryReport {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_deviation: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub num_symmetry_operations: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub n_primitives: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point_group: Option<PointGroup>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space_group: Option<SpaceGroup>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub symop: Vec<SymOp>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct PointGroup {
    pub id: i64,
    pub schoenflies: String,
    pub hermann_mauguin: String,
    pub hermann_mauguin_full: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct SpaceGroup {
    pub id: i64,
    pub international: String,
    pub hall: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct SymOp {
    pub rotation: ThreeByThreeMatrix,
    pub displacement: ThreeVector,
    pub symmetry_related: Vec<AtomIndex>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct ConstraintsReport {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub num_ionic_constraints: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub num_cell_constraints: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub com_constrained: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell_constraints: Option<Vec<i64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ionic_constraints: Option<Vec<AtomEntry<Vec<ThreeVector>>>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct KPoints {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kpoint_mp_grid: Option<[i64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kpoint_mp_offset: Option<ThreeVector>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub num_kpoints: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub points: Option<Vec<KPoint>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct KPoint {
    pub qpt: ThreeVector,
    pub weight: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct InitialSpin {
    pub spin: f64,
    pub magmom: f64,
    pub fix: bool,
}

/// Initial atomic position: fractional coordinates, or a VCA mixture component.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub enum InitialPosition {
    Plain(ThreeVector),
    Mixture { pos: ThreeVector, weight: f64 },
}

impl CellSections {
    /// Try to recognise a section starting at `line`; if so consume it (reading
    /// further lines from `r` as needed) and return `Ok(true)`.
    pub(super) fn handle<R: BufRead>(
        &mut self,
        line: &str,
        r: &mut LineReader<R>,
        ctx: &Ctx,
    ) -> Result<bool, ParseError> {
        if line.contains("Quantisation axis") {
            if ctx.wants(CastepFilters::SPECIES_PROPS) {
                self.quantisation_axis =
                    Some(numbers_in(line).into_iter().filter_map(parse_f64).collect());
            }
            return Ok(true);
        }
        if ps_shell_species(line).is_some() {
            if let Some(block) = Block::read_until(r, line, is_blank, 2, false)? {
                if ctx.wants(CastepFilters::SPECIES_PROPS) {
                    self.add_ps_energy(&block, r);
                }
            }
            return Ok(true);
        }
        if line.contains("Mass of species in AMU") {
            if let Some(block) = Block::read_until(r, line, is_blank, 1, false)? {
                if ctx.wants(CastepFilters::SPECIES_PROPS) {
                    self.add_masses(&block, r);
                }
            }
            return Ok(true);
        }
        if line.contains("Electric Quadrupole Moment") {
            if let Some(block) =
                Block::read_until(r, line, |l| is_blank(l) || is_border(l, 'x'), 1, false)?
            {
                if ctx.wants(CastepFilters::SPECIES_PROPS) {
                    self.add_quadrupoles(&block, r);
                }
            }
            return Ok(true);
        }
        if line.contains("Files used for pseudopotentials") {
            if let Some(block) = Block::read_until(r, line, is_blank, 1, false)? {
                if ctx.wants(CastepFilters::SPECIES_PROPS) {
                    self.add_pseudopots(&block, r, ctx);
                }
            }
            return Ok(true);
        }
        if is_pspot_report_header(line) {
            if let Some(block) = Block::read_until(r, line, |l| is_border(l, '='), 1, false)? {
                if ctx.wants(CastepFilters::PSPOT) {
                    let lines: Vec<&str> = block.iter().collect();
                    self.pspot_detail.push(parse_pspot_report(&lines));
                }
            }
            return Ok(true);
        }
        if let Some(entry) = pspot_debug_line(line) {
            if ctx.wants(CastepFilters::PSPOT) {
                self.pspot_debug.push(entry);
            }
            return Ok(true);
        }
        if is_pair_params_header(line) {
            if let Some(block) = Block::read_until(r, line, is_blank, 1, false)? {
                if ctx.wants(CastepFilters::PARAMETERS) {
                    let lines: Vec<&str> = block.iter().collect();
                    self.pair_params
                        .push(parse_pair_params(&lines, block.start_line, r));
                }
            }
            return Ok(true);
        }
        if line.contains("DFT-D parameters") {
            if let Some(block) = Block::read_until(r, line, is_blank, 3, false)? {
                if ctx.wants(CastepFilters::PARAMETERS) {
                    let lines: Vec<&str> = block.iter().collect();
                    self.dftd = Some(parse_dftd(&lines, block.start_line, r));
                }
            }
            return Ok(true);
        }
        if line.trim() == "Unit Cell" {
            if let Some(block) = Block::read_until(r, line, is_blank, 3, false)? {
                if ctx.wants(CastepFilters::CELL) {
                    let lines: Vec<&str> = block.iter().collect();
                    self.initial_cell = Some(parse_unit_cell(&lines, block.start_line, r));
                }
            }
            return Ok(true);
        }
        if line.trim() == "Symmetry and Constraints" {
            if let Some(block) =
                Block::read_until(r, line, |l| l.contains("Cell constraints are"), 1, false)?
            {
                if ctx.wants(CastepFilters::SYMMETRIES) {
                    let lines: Vec<&str> = block.iter().collect();
                    let (sym, con) = parse_symmetry(&lines, block.start_line, r);
                    self.symmetries = Some(sym);
                    self.constraints = Some(con);
                }
            }
            return Ok(true);
        }
        if let Some(mode) = tss_mode(line) {
            if let Some(block) = Block::read_until(r, line, |l| is_border(l, 'x'), 2, false)? {
                if ctx
                    .filters
                    .contains(CastepFilters::TSS | CastepFilters::POSITION)
                {
                    let lines: Vec<&str> = block.iter().collect();
                    let atoms = atom_vectors(&lines);
                    if mode {
                        self.reactant = Some(atoms);
                    } else {
                        self.product = Some(atoms);
                    }
                }
            }
            return Ok(true);
        }
        if is_labelled_positions_header(line) {
            if let Some(block) = Block::read_until(r, line, |l| is_border(l, 'x'), 1, false)? {
                if ctx.wants(CastepFilters::POSITION) {
                    let lines: Vec<&str> = block.iter().collect();
                    let (positions, labels) = parse_labelled_positions(&lines);
                    self.initial_positions = Some(positions);
                    self.labels = Some(labels);
                }
            }
            return Ok(true);
        }
        if is_mixture_header(line) {
            if let Some(block) = Block::read_until(r, line, |l| is_border(l, 'x'), 1, false)? {
                if ctx.wants(CastepFilters::POSITION) {
                    let lines: Vec<&str> = block.iter().collect();
                    self.initial_positions = Some(parse_mixture_positions(&lines));
                }
            }
            return Ok(true);
        }
        if line.contains("Fractional coordinates of atoms") {
            if let Some(block) = Block::read_until(r, line, |l| is_border(l, 'x'), 1, false)? {
                if ctx.wants(CastepFilters::POSITION) {
                    let lines: Vec<&str> = block.iter().collect();
                    self.initial_positions = Some(
                        atom_vectors(&lines)
                            .into_iter()
                            .map(|e| AtomEntry {
                                species: e.species,
                                index: e.index,
                                value: InitialPosition::Plain(e.value),
                            })
                            .collect(),
                    );
                }
            }
            return Ok(true);
        }
        if line.contains("Supercell generated") {
            self.supercell = parse_supercell(line);
            if self.supercell.is_none() {
                r.warn("supercell matrix needs nine numbers; skipped");
            }
            return Ok(true);
        }
        if line.contains("User Supplied Ionic Velocities") {
            if let Some(block) = Block::read_until(r, line, |l| is_border(l, 'x'), 1, false)? {
                if ctx.wants(CastepFilters::POSITION) {
                    let lines: Vec<&str> = block.iter().collect();
                    self.initial_velocities = Some(atom_vectors(&lines));
                }
            }
            return Ok(true);
        }
        if line.contains("Initial magnetic") {
            if let Some(block) = Block::read_until(r, line, |l| is_border(l, 'x'), 1, false)? {
                if ctx.wants(CastepFilters::PARAMETERS) {
                    let lines: Vec<&str> = block.iter().collect();
                    self.initial_spins = Some(parse_initial_spins(&lines));
                }
            }
            return Ok(true);
        }
        if line.contains("External pressure/stress") {
            if let Some(block) = Block::read_lines(r, line, 3, false)? {
                if ctx.wants(CastepFilters::PARAMETERS) {
                    let stress: Vec<f64> = block
                        .iter()
                        .flat_map(numbers_in)
                        .filter_map(parse_f64)
                        .collect();
                    self.target_stress.push(stress);
                }
            }
            return Ok(true);
        }
        if let Some(value) = dedlne_value(line) {
            self.dedlne = Some(value);
            return Ok(true);
        }
        if line.contains("k-Points For BZ Sampling") {
            if let Some(block) = Block::read_until(r, line, is_blank, 1, false)? {
                if ctx.wants(CastepFilters::PARAMETERS) {
                    let lines: Vec<&str> = block.iter().collect();
                    self.k_points = Some(parse_kpoints_spec(&lines));
                }
            }
            return Ok(true);
        }
        if is_kpoint_list_header(line) {
            if let Some(block) = Block::read_until(r, line, |l| is_border(l, '+'), 1, false)? {
                if ctx.wants(CastepFilters::PARAMETERS) {
                    let lines: Vec<&str> = block.iter().collect();
                    self.k_points = Some(parse_kpoints_list(&lines));
                }
            }
            return Ok(true);
        }
        if line.contains("Applied Electric Field") {
            if ctx.wants(CastepFilters::PARAMETERS) {
                match r.next_line()? {
                    Some(next) => {
                        let next = next.to_owned();
                        self.applied_field = Some(
                            numbers_in(&next)
                                .into_iter()
                                .filter_map(parse_f64)
                                .collect(),
                        );
                    }
                    None => r.warn("truncated file: applied field values missing"),
                }
            }
            return Ok(true);
        }
        Ok(false)
    }

    fn species_entry(&mut self, spec: &str) -> &mut SpeciesProperties {
        self.species_properties.entry(spec.to_owned()).or_default()
    }

    fn add_ps_energy<R: BufRead>(&mut self, block: &Block, r: &mut LineReader<R>) {
        let lines: Vec<&str> = block.iter().collect();
        let energy = lines
            .get(2)
            .and_then(|l| numbers_in(l).get(1).copied())
            .and_then(parse_f64);
        let (Some(spec), Some(energy)) = (lines.first().and_then(|l| ps_shell_species(l)), energy)
        else {
            r.warn_at(
                block.start_line,
                "malformed pseudo-atomic energy block; skipped",
            );
            return;
        };
        let spilling: Vec<f64> = lines
            .iter()
            .skip(3)
            .filter(|l| l.contains("Charge spilling"))
            .filter_map(|l| numbers_in(l).last().copied().and_then(parse_f64))
            .map(|v| 0.01 * v)
            .collect();
        let entry = self.species_entry(spec);
        entry.pseudo_atomic_energy = Some(energy);
        if !spilling.is_empty() {
            entry.charge_spilling = Some(spilling);
        }
    }

    fn add_masses<R: BufRead>(&mut self, block: &Block, r: &mut LineReader<R>) {
        let lines: Vec<&str> = block.iter().collect();
        for row in spec_rows(&lines) {
            match row.as_slice() {
                [spec, val] => match parse_f64(val) {
                    Some(mass) => self.species_entry(spec).mass = Some(mass),
                    None => r.warn_at(block.start_line, format!("bad species mass {val:?}")),
                },
                _ => r.warn_at(block.start_line, "unexpected species mass row; skipped"),
            }
        }
    }

    fn add_quadrupoles<R: BufRead>(&mut self, block: &Block, r: &mut LineReader<R>) {
        let lines: Vec<&str> = block.iter().collect();
        for row in spec_rows(&lines) {
            match row.as_slice() {
                [spec, val, ..] => match parse_f64(val) {
                    Some(q) => self.species_entry(spec).electric_quadrupole_moment = Some(q),
                    None => r.warn_at(block.start_line, format!("bad quadrupole moment {val:?}")),
                },
                _ => r.warn_at(block.start_line, "unexpected quadrupole row; skipped"),
            }
        }
    }

    fn add_pseudopots<R: BufRead>(&mut self, block: &Block, r: &mut LineReader<R>, ctx: &Ctx) {
        let lines: Vec<&str> = block.iter().collect();
        for row in spec_rows(&lines) {
            let [spec, val] = row.as_slice() else {
                r.warn_at(block.start_line, "unexpected pseudopotential row; skipped");
                continue;
            };
            let pot = if ctx.wants(CastepFilters::PSPOT) && val.contains('|') {
                match parse_pspot_string(val) {
                    Some(info) => Pseudopot::Otfg(Box::new(info)),
                    None => {
                        r.warn_at(
                            block.start_line,
                            format!("could not parse pseudopotential string {val:?}"),
                        );
                        Pseudopot::File((*val).to_owned())
                    }
                }
            } else {
                Pseudopot::File((*val).to_owned())
            };
            self.species_entry(spec).pseudopot = Some(pot);
        }
    }
}

// ---------------------------------------------------------------------------
// Line recognisers
// ---------------------------------------------------------------------------

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_word_or_colon(c: char) -> bool {
    is_word(c) || c == ':'
}

fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// Length of a `\d[spdf]\d{0,2}` shell label prefix such as `3d6`.
fn shell_prefix_len(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    if !b.first()?.is_ascii_digit() {
        return None;
    }
    if !matches!(b.get(1), Some(c) if b"spdf".contains(c)) {
        return None;
    }
    let mut n = 2;
    while n < 4 && b.get(n).is_some_and(u8::is_ascii_digit) {
        n += 1;
    }
    Some(n)
}

/// An orbital label such as `2s`, `3p1/2`.
fn is_orbital(tok: &str) -> bool {
    let Some(n) = shell_prefix_len(tok) else {
        return false;
    };
    let rest = tok.get(n..).unwrap_or("");
    rest.is_empty() || rest.strip_prefix('/').is_some_and(is_digits)
}

/// Length of the longest CASTEP number (`NUMBER_RE`) starting at the beginning of `s`.
fn num_prefix(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let digits = |mut i: usize| {
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        i
    };
    let mut i = usize::from(matches!(b.first(), Some(b'+' | b'-')));
    let int_end = digits(i);
    let int_digits = int_end - i;
    i = int_end;
    if b.get(i) == Some(&b'.') {
        let frac_end = digits(i + 1);
        let frac_digits = frac_end - (i + 1);
        if int_digits == 0 && frac_digits == 0 {
            return None;
        }
        i = frac_end;
    } else if int_digits == 0 {
        return None;
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        let mut j = i + 1;
        if matches!(b.get(j), Some(b'+' | b'-')) {
            j += 1;
        }
        let e0 = j;
        while j < e0 + 3 && b.get(j).is_some_and(u8::is_ascii_digit) {
            j += 1;
        }
        if j > e0 {
            i = j;
        }
    }
    Some(i)
}

fn is_num(tok: &str) -> bool {
    num_prefix(tok) == Some(tok.len())
}

fn num(tok: &str) -> Option<f64> {
    if is_num(tok) {
        parse_f64(tok)
    } else {
        None
    }
}

fn nums(toks: &[&str]) -> Option<Vec<f64>> {
    toks.iter().map(|t| num(t)).collect()
}

/// `Pseudo atomic calculation performed for <Sp> <shell>...`: the species.
fn ps_shell_species(line: &str) -> Option<&str> {
    let rest = line
        .split_once("Pseudo atomic calculation performed for")?
        .1;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let mut toks = rest.split_whitespace();
    let spec = toks.next()?;
    if !is_species_token(spec) {
        return None;
    }
    shell_prefix_len(toks.next()?)?;
    Some(spec)
}

fn is_pspot_report_header(line: &str) -> bool {
    let Some(inner) = line
        .trim()
        .strip_prefix('|')
        .and_then(|s| s.strip_suffix('|'))
    else {
        return false;
    };
    inner
        .trim_start()
        .strip_prefix("Pseudopotential Report")
        .is_some_and(|rest| !rest.is_empty() && !rest.contains('|'))
}

fn pspot_debug_line(line: &str) -> Option<PSPotDebug> {
    let toks: Vec<&str> = line.split_whitespace().collect();
    let [kind, "eigenvalue", "nl", nl, "=", val, ..] = toks.as_slice() else {
        return None;
    };
    if !matches!(*kind, "AE" | "PS") || !is_digits(nl) {
        return None;
    }
    Some(PSPotDebug {
        r#type: (*kind).to_owned(),
        nl: parse_i64(nl)?,
        eigenvalue: num(val)?,
    })
}

fn is_pair_params_header(line: &str) -> bool {
    let t = line.trim();
    let after_tag = t.trim_start_matches(is_word).trim_start();
    let Some(rest) = after_tag.strip_prefix('*') else {
        return false;
    };
    let rest = rest.trim_start_matches('*').trim_start();
    let Some(rest) = rest.strip_prefix("PairParams") else {
        return false;
    };
    let rest = rest.trim_start();
    !rest.is_empty() && rest.bytes().all(|b| b == b'*')
}

/// `^\s*\w*\s*\*+\s*$` (a table border such as `****` or `SR ****`).
fn is_star_border(line: &str) -> bool {
    let rest = line.trim().trim_start_matches(is_word).trim_start();
    !rest.is_empty() && rest.bytes().all(|b| b == b'*')
}

fn tss_mode(line: &str) -> Option<bool> {
    let inner = line.trim().strip_prefix('x')?.strip_suffix('x')?;
    match inner.trim() {
        "Reactant" => Some(true),
        "Product" => Some(false),
        _ => None,
    }
}

fn is_labelled_positions_header(line: &str) -> bool {
    line.split_once("Fractional coordinates of atoms")
        .is_some_and(|(_, rest)| {
            rest.trim_start().starts_with("User-defined") && rest.starts_with(char::is_whitespace)
        })
}

fn is_mixture_header(line: &str) -> bool {
    line.split_once("Mixture").is_some_and(|(_, rest)| {
        rest.trim_start()
            .starts_with("Fractional coordinates of atoms")
            && rest.starts_with(char::is_whitespace)
    })
}

fn is_kpoint_list_header(line: &str) -> bool {
    let t = line.trim();
    let Some(inner) = t.strip_prefix('+').and_then(|s| s.strip_suffix('+')) else {
        return false;
    };
    inner.split_whitespace().collect::<Vec<_>>()
        == ["Number", "Fractional", "coordinates", "Weight"]
}

/// `finite basis dEtot/dlog(Ecut) = <float>`.
fn dedlne_value(line: &str) -> Option<f64> {
    let rest = line
        .split_once("finite basis dEtot/dlog(Ecut) =")?
        .1
        .strip_prefix(' ')?
        .trim_start();
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '+' | '-' | '.')))
        .unwrap_or(rest.len());
    let tok = rest.get(..end)?;
    if tok.contains('.') {
        num(tok)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Species properties and pseudopotentials
// ---------------------------------------------------------------------------

/// Rows of a species table as upstream `_process_spec_prop` returns them.
fn spec_rows<'a>(lines: &[&'a str]) -> Vec<Vec<&'a str>> {
    let mut out = Vec::new();
    for &line in lines {
        let words: Vec<&str> = line.split_whitespace().collect();
        let Some(&first) = words.first() else {
            continue;
        };
        if words.last() == Some(&"on-the-fly") {
            out.push(vec![first, "on-the-fly"]);
        } else if is_species_token(first) {
            out.push(words);
        }
    }
    out
}

fn parse_pspot_report(lines: &[&str]) -> PSPotReport {
    let mut rep = PSPotReport::default();
    for &line in lines {
        if let Some(orb) = pspot_reference_row(line) {
            rep.reference_electronic_structure.push(orb);
        } else if let Some(def) = pspot_definition_row(line) {
            rep.pseudopotential_definition.push(def);
        } else if let Some((element, charge, theory)) = pspot_element_line(line) {
            rep.element = Some(element);
            rep.ionic_charge = Some(charge);
            rep.level_of_theory = Some(theory);
        } else if let Some(solver) = pspot_solver_line(line) {
            rep.solver = Some(solver);
        } else if let Some(info) = pspot_full_line(line) {
            rep.detail = Some(info);
        } else if line.contains("Augmentation charge Rinner") {
            rep.augmentation_charge_rinner =
                Some(numbers_in(line).into_iter().filter_map(parse_f64).collect());
        } else if line.contains("Partial core correction Rc") {
            rep.partial_core_correction =
                Some(numbers_in(line).into_iter().filter_map(parse_f64).collect());
        }
    }
    rep
}

/// Inner tokens of a `| ... |` table row.
fn bordered_tokens(line: &str) -> Option<Vec<&str>> {
    let inner = line.trim().strip_prefix('|')?.strip_suffix('|')?;
    Some(inner.split_whitespace().collect())
}

fn pspot_reference_row(line: &str) -> Option<PSPotOrbital> {
    let toks = bordered_tokens(line)?;
    let [orb, occ, energy] = toks.as_slice() else {
        return None;
    };
    if !is_orbital(orb) {
        return None;
    }
    Some(PSPotOrbital {
        orb: (*orb).to_owned(),
        occupation: num(occ)?,
        energy: num(energy)?,
    })
}

fn pspot_definition_row(line: &str) -> Option<PSPotDefinition> {
    let toks = bordered_tokens(line)?;
    let (beta, l, j, rest) = match toks.as_slice() {
        [beta, l, e, rc, scheme, norm] => (*beta, *l, None, [*e, *rc, *scheme, *norm]),
        [beta, l, j, e, rc, scheme, norm] => (*beta, *l, Some(*j), [*e, *rc, *scheme, *norm]),
        _ => return None,
    };
    let beta = if is_digits(beta) {
        PSPotBeta::Index(parse_i64(beta)?)
    } else if beta == "loc" {
        PSPotBeta::Loc(beta.to_owned())
    } else {
        return None;
    };
    let [e, rc, scheme, norm] = rest;
    if !is_digits(l) || !is_word_str(scheme) || !is_digits(norm) {
        return None;
    }
    let j = match j {
        Some(j) if is_digits(j) => Some(parse_i64(j)?),
        Some(_) => return None,
        None => None,
    };
    Some(PSPotDefinition {
        beta,
        l: parse_i64(l)?,
        j,
        e: num(e)?,
        rc: num(rc)?,
        scheme: scheme.to_owned(),
        norm: parse_i64(norm)?,
    })
}

fn is_word_str(s: &str) -> bool {
    !s.is_empty() && s.chars().all(is_word)
}

/// `Element: Mn Ionic charge: 15.00 Level of theory: LDA`. Upstream matches the
/// literal single spaces, so a double space after `charge:` means no match.
fn pspot_element_line(line: &str) -> Option<(String, f64, String)> {
    let rest = line.split_once("Element: ")?.1;
    let sp_len = 1 + rest
        .get(1..)?
        .bytes()
        .take(2)
        .take_while(u8::is_ascii_lowercase)
        .count();
    let element = rest.get(..sp_len)?;
    if !rest.starts_with(|c: char| c.is_ascii_uppercase()) {
        return None;
    }
    let after = rest.get(sp_len..)?;
    if !after.starts_with(char::is_whitespace) {
        return None;
    }
    let after = after.trim_start().strip_prefix("Ionic charge: ")?;
    let charge_len = num_prefix(after)?;
    let charge_tok = after.get(..charge_len)?;
    if !charge_tok.contains('.') {
        return None;
    }
    let after = after.get(charge_len..)?;
    if !after.starts_with(char::is_whitespace) {
        return None;
    }
    let theory: String = after
        .trim_start()
        .strip_prefix("Level of theory: ")?
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    if theory.is_empty() {
        return None;
    }
    Some((element.to_owned(), num(charge_tok)?, theory))
}

fn pspot_solver_line(line: &str) -> Option<String> {
    let rest = line.split_once("Atomic Solver:")?.1;
    let raw: String = rest
        .chars()
        .take_while(|c| is_word(*c) || c.is_whitespace() || *c == '-')
        .collect();
    let solver = normalise_string(&raw);
    (!solver.is_empty()).then_some(solver)
}

fn pspot_full_line(line: &str) -> Option<PSPotStrInfo> {
    let info = info_prefix(line)?;
    let tail = line.get(info.end..)?;
    let run = tail.find(char::is_whitespace).unwrap_or(tail.len());
    if run == 0 {
        return None;
    }
    parse_pspot_string(line.get(..info.end + run)?)
}

// ---------------------------------------------------------------------------
// On-the-fly pseudopotential strings (upstream `_parse_pspot_string`)
// ---------------------------------------------------------------------------

struct InfoFields {
    local_energy: Option<f64>,
    local_channel: f64,
    core_radius: f64,
    beta_radius: Option<f64>,
    r_inner: Option<f64>,
    coarse: f64,
    medium: f64,
    fine: f64,
    end: usize,
}

/// The `PSPOT_INFO_RE` prefix of an OTFG string, anchored at the start of `s`.
fn info_prefix(s: &str) -> Option<InfoFields> {
    let b = s.as_bytes();
    let mut p = usize::from(b.first() == Some(&b'-'));
    let mut local_energy = None;
    let ws_end = p + s.get(p..)?.len() - s.get(p..)?.trim_start().len();
    if ws_end > p {
        if let Some(n) = s.get(ws_end..).and_then(num_prefix) {
            if s.get(ws_end + n..).is_some_and(|t| t.starts_with('=')) {
                local_energy = s.get(ws_end..ws_end + n).and_then(parse_f64);
                p = ws_end + n + 1;
            }
        }
    }
    if b.get(p) == Some(&b'-') {
        p += 1;
    }
    let ch_start = p;
    while b.get(p).is_some_and(u8::is_ascii_digit) {
        p += 1;
    }
    if p == ch_start {
        return None;
    }
    let local_channel = parse_f64(s.get(ch_start..p)?)?;
    if b.get(p) == Some(&b'-') {
        p += 1;
    }
    if b.get(p) != Some(&b'|') {
        return None;
    }
    p += 1;

    let rest = s.get(p..)?;
    let parts: Vec<&str> = rest.split('|').collect();
    let consumed = |k: usize| -> usize { parts.iter().take(k).map(|x| x.len() + 1).sum() };
    let beta_form = parts.len() >= 7 && parts.iter().take(6).all(|x| is_num(x));
    let plain_form = parts.len() >= 5 && parts.iter().take(4).all(|x| is_num(x));
    let (vals, used) = if beta_form {
        (nums(parts.get(..6)?)?, consumed(6))
    } else if plain_form {
        (nums(parts.get(..4)?)?, consumed(4))
    } else {
        return None;
    };
    let (core_radius, beta_radius, r_inner, coarse, medium, fine) = match vals.as_slice() {
        [c, b, ri, co, me, f] => (*c, Some(*b), Some(*ri), *co, *me, *f),
        [c, co, me, f] => (*c, None, None, *co, *me, *f),
        _ => return None,
    };
    Some(InfoFields {
        local_energy,
        local_channel,
        core_radius,
        beta_radius,
        r_inner,
        coarse,
        medium,
        fine,
        end: p + used,
    })
}

/// Remove the first `-` of the head (the poly-fit marker) as upstream does.
fn remove_polyfit(s: &str) -> String {
    let Some((head, tail)) = s.split_once('|') else {
        return s.to_owned();
    };
    match head.rfind('-') {
        Some(p) => format!(
            "{}{}|{tail}",
            head.get(..p).unwrap_or(""),
            head.get(p + 1..).unwrap_or("")
        ),
        None => s.to_owned(),
    }
}

/// Remove the first bracketed group `open ... close` whose items satisfy `valid`.
/// Returns `Err(())` when the opener is present but no group is valid.
fn take_group(
    s: &mut String,
    open: char,
    close: char,
    allow_empty: bool,
    valid: impl Fn(&str) -> bool,
) -> Result<Option<Vec<String>>, ()> {
    if !s.contains(open) {
        return Ok(None);
    }
    let found = s.match_indices(open).find_map(|(i, _)| {
        let body_start = i + open.len_utf8();
        let body_len = s.get(body_start..)?.find(close)?;
        let content = s.get(body_start..body_start + body_len)?;
        let items: Vec<String> = if content.is_empty() {
            if !allow_empty {
                return None;
            }
            vec![String::new()]
        } else {
            content.split(',').map(str::to_owned).collect()
        };
        if !content.is_empty() && !items.iter().all(|x| valid(x)) {
            return None;
        }
        Some((i, body_start + body_len + close.len_utf8(), items))
    });
    let Some((start, end, items)) = found else {
        return Err(());
    };
    s.replace_range(start..end, "");
    Ok(Some(items))
}

/// A `SHELL` item of an adjustment or test list: `\d[spdf]\d{0,2}` plus optional float.
fn is_shell_item(item: &str) -> bool {
    let Some(n) = shell_prefix_len(item) else {
        return false;
    };
    let rest = item.get(n..).unwrap_or("");
    if rest.is_empty() {
        return true;
    }
    let rest = rest.strip_prefix(['+', '-']).unwrap_or(rest);
    let Some((int, frac)) = rest.split_once('.') else {
        return false;
    };
    let digits_ok = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    digits_ok(int) && digits_ok(frac) && !(int.is_empty() && frac.is_empty())
}

fn parse_beta_function(group: &str) -> Option<BetaFunction> {
    let b = group.as_bytes();
    let orb = *b.first()?;
    let shell_ind = *b.get(1)?;
    if !orb.is_ascii_digit() || !shell_ind.is_ascii_digit() {
        return None;
    }
    let shell_ind = usize::from(shell_ind - b'0');
    let shell = SHELLS.get(shell_ind)?;
    let projectors = projector_chunks(group.get(2..)?)
        .into_iter()
        .map(parse_projector)
        .collect::<Option<Vec<_>>>()?;
    Some(BetaFunction {
        orbital: i64::from(orb - b'0'),
        shell: (*shell).to_owned(),
        shell_ind: i64::try_from(shell_ind).ok()?,
        projectors,
    })
}

/// Split `U2.1U+1.1` into `["U2.1", "U+1.1"]` (each projector type plus its suffix).
fn projector_chunks(s: &str) -> Vec<&str> {
    let starts: Vec<usize> = s
        .char_indices()
        .filter(|(_, c)| PROJ_TYPES.contains(*c))
        .map(|(i, _)| i)
        .collect();
    starts
        .iter()
        .enumerate()
        .filter_map(|(k, &start)| {
            let end = starts.get(k + 1).copied().unwrap_or(s.len());
            s.get(start..end)
        })
        .collect()
}

/// Length of an unsigned `FP_NUM_RE` prefix (`\d+\.?\d*|\d*\.\d+`).
fn fp_prefix(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let mut i = 0;
    while b.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    let int_digits = i;
    if b.get(i) == Some(&b'.') {
        let mut j = i + 1;
        while b.get(j).is_some_and(u8::is_ascii_digit) {
            j += 1;
        }
        if int_digits > 0 || j > i + 1 {
            return Some(j);
        }
    }
    (int_digits > 0).then_some(int_digits)
}

fn parse_projector(chunk: &str) -> Option<Projector> {
    let kind = chunk.get(..1)?;
    let mut i = 1;
    let beta_rc = match chunk.get(i..).and_then(fp_prefix) {
        Some(n) => {
            i += n;
            parse_f64(chunk.get(i - n..i)?)
        }
        None => None,
    };
    let mut beta_e = None;
    let sign_at = |k: usize| matches!(chunk.as_bytes().get(k), Some(b'+' | b'-'));
    let eq_at = chunk.as_bytes().get(i) == Some(&b'=');
    let value_start = if eq_at {
        Some(if sign_at(i + 1) { i + 2 } else { i + 1 })
    } else if sign_at(i) {
        Some(i + 1)
    } else {
        None
    };
    if let Some(j) = value_start {
        if let Some(n) = chunk.get(j..).and_then(fp_prefix) {
            beta_e = parse_f64(chunk.get(j..j + n)?);
            i = j + n;
        }
    }
    let beta_delta = if chunk.as_bytes().get(i) == Some(&b'@') {
        chunk
            .get(i + 1..)
            .and_then(fp_prefix)
            .and_then(|n| parse_f64(chunk.get(i + 1..i + 1 + n)?))
    } else {
        None
    };
    Some(Projector {
        r#type: kind.to_owned(),
        beta_rc,
        beta_e,
        beta_delta,
    })
}

/// Parse an OTFG string. Returns `None` when it does not follow the CASTEP layout.
fn parse_pspot_string(input: &str) -> Option<PSPotStrInfo> {
    let print = input.contains('[');
    let head_end = input.find('|').unwrap_or(input.len().saturating_sub(1));
    let poly_fit = input.get(..head_end).is_some_and(|h| h.contains('-'));

    let mut s = remove_polyfit(input);
    let adjustment = take_group(&mut s, '{', '}', false, is_shell_item).ok()?;
    let testing = take_group(&mut s, '[', ']', true, is_shell_item).ok()?;
    let flags = take_group(&mut s, '(', ')', false, |_| true).ok()?;

    let info = info_prefix(&s)?;
    let remainder = s.get(info.end..)?.to_owned();
    let beta_functions = remainder
        .split(':')
        .map(parse_beta_function)
        .collect::<Option<Vec<_>>>()?;
    Some(PSPotStrInfo {
        print,
        poly_fit,
        beta_functions,
        string: input.to_owned(),
        adjustment,
        testing,
        flags,
        local_energy: info.local_energy,
        local_channel: info.local_channel,
        core_radius: info.core_radius,
        beta_radius: info.beta_radius,
        r_inner: info.r_inner,
        coarse: info.coarse,
        medium: info.medium,
        fine: info.fine,
        beta_function_string: remainder,
    })
}

// ---------------------------------------------------------------------------
// Pair potentials
// ---------------------------------------------------------------------------

struct PairVal {
    typ: String,
    label: String,
    params: Vec<f64>,
}

/// `[tag] * label p1 [p2 ...] [unit] * <-- TYPE` with 1..=`max` numeric parameters.
fn parse_pair_value(line: &str, max: usize) -> Option<PairVal> {
    let t = line.trim_start();
    let word_len = t.find(|c: char| !is_word(c)).unwrap_or(t.len());
    let tag = t.get(..word_len).filter(|s| !s.is_empty());
    let rest = t.get(word_len..)?.trim_start().strip_prefix('*')?;
    let (body, after) = rest.split_once("<--")?;
    let after = after.trim_start();
    let typ_len = after.find(|c: char| !is_word(c)).unwrap_or(after.len());
    let typ = after.get(..typ_len).filter(|s| !s.is_empty())?;

    let body = body.trim_end().strip_suffix('*')?.trim();
    let toks: Vec<&str> = body.split_whitespace().collect();
    let (label, mut values) = toks.split_first()?;
    if !is_word_str(label) {
        return None;
    }
    if values.last().is_some_and(|v| num(v).is_none()) {
        values = values.get(..values.len() - 1)?;
    }
    if values.is_empty() || values.len() > max {
        return None;
    }
    let params = nums(values)?;
    let typ = match tag {
        Some(tg) => format!("{tg}_{typ}"),
        None => typ.to_owned(),
    };
    Some(PairVal {
        typ,
        label: (*label).to_owned(),
        params,
    })
}

/// `H  -H  He -He`: species pairs on a two-body header line.
fn two_body_pairs(line: &str) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    for (p, _) in line.match_indices('-') {
        let left = line.get(..p).unwrap_or("").trim_end();
        let left_head = left.trim_end_matches(is_word_or_colon);
        let lword = left.get(left_head.len()..).unwrap_or("");
        let right = line.get(p + 1..).unwrap_or("").trim_start();
        let rlen = right
            .find(|c: char| !is_word_or_colon(c))
            .unwrap_or(right.len());
        let rword = right.get(..rlen).unwrap_or("");
        if is_species_token(lword) && is_species_token(rword) {
            out.push(vec![lword.to_owned(), rword.to_owned()]);
        }
    }
    out
}

/// `*  H  *` (one species between stars).
fn one_body_species(line: &str) -> Option<Vec<String>> {
    let inner = star_inner(line)?;
    let toks: Vec<&str> = inner.split_whitespace().collect();
    match toks.as_slice() {
        [sp] if is_species_token(sp) => Some(vec![(*sp).to_owned()]),
        _ => None,
    }
}

/// `*  H   H   H  *` (three species between stars).
fn three_body_species(line: &str) -> Option<Vec<String>> {
    let inner = star_inner(line)?;
    let toks: Vec<&str> = inner.split_whitespace().collect();
    match toks.as_slice() {
        [a, b, c] if [a, b, c].iter().all(|s| is_species_token(s)) => {
            Some(vec![(*a).to_owned(), (*b).to_owned(), (*c).to_owned()])
        }
        _ => None,
    }
}

fn star_inner(line: &str) -> Option<&str> {
    let t = line.trim();
    let t = t.trim_start_matches(is_word).trim_start();
    Some(t.strip_prefix('*')?.trim_end().strip_suffix('*')?.trim())
}

fn insert_pair_values(
    out: &mut BTreeMap<String, BTreeMap<String, PairParamValue>>,
    val: PairVal,
    labels: &[Vec<String>],
) {
    let slot = out
        .entry(val.typ)
        .or_default()
        .entry(val.label)
        .or_insert_with(|| PairParamValue::Species(BTreeMap::new()));
    let mut map = match std::mem::replace(slot, PairParamValue::Species(BTreeMap::new())) {
        PairParamValue::Species(m) => m,
        PairParamValue::Scalar(_) => BTreeMap::new(),
    };
    for (species, value) in labels.iter().zip(val.params) {
        map.insert(species.join("_"), value);
    }
    *slot = PairParamValue::Species(map);
}

fn parse_pair_params<R: BufRead>(lines: &[&str], base: usize, r: &mut LineReader<R>) -> PairParams {
    let mut out: BTreeMap<String, BTreeMap<String, PairParamValue>> = BTreeMap::new();
    let mut labels: Vec<Vec<String>> = Vec::new();
    let mut i = 0;
    while let Some(&line) = lines.get(i) {
        if line.contains("Two Body") {
            let end = sub_block_end(lines, i, is_star_border);
            let last = end.unwrap_or(lines.len().saturating_sub(1));
            if end.is_none() {
                r.warn_at(base + i, "truncated PairParams two-body block");
            }
            for &sub in lines.iter().take(last + 1).skip(i) {
                let pairs = two_body_pairs(sub);
                if !pairs.is_empty() {
                    labels = pairs;
                } else if let Some(val) = parse_pair_value(sub, 4) {
                    if labels.is_empty() {
                        r.warn_at(base + i, "pair parameter value before any species label");
                    } else {
                        insert_pair_values(&mut out, val, &labels);
                    }
                } else if let Some(species) = one_body_species(sub) {
                    labels = vec![species];
                }
            }
            i = last + 1;
        } else if line.contains("Three Body") {
            let end = sub_block_end(lines, i, |l| is_border(l, '*'));
            let last = end.unwrap_or(lines.len().saturating_sub(1));
            if end.is_none() {
                r.warn_at(base + i, "truncated PairParams three-body block");
            }
            for &sub in lines.iter().take(last + 1).skip(i) {
                if let Some(species) = three_body_species(sub) {
                    labels = vec![species];
                } else if let Some(val) = parse_pair_value(sub, 1) {
                    if labels.is_empty() {
                        r.warn_at(base + i, "three-body value before any species label");
                    } else {
                        insert_pair_values(&mut out, val, &labels);
                    }
                }
            }
            i = last + 1;
        } else {
            if let Some(val) = parse_pair_value(line, 1) {
                if let Some(&value) = val.params.first() {
                    out.entry(val.typ)
                        .or_default()
                        .insert(val.label, PairParamValue::Scalar(value));
                }
            }
            i += 1;
        }
    }
    PairParams(out)
}

/// Index of the first line after `start` that satisfies `is_end`.
fn sub_block_end(lines: &[&str], start: usize, is_end: impl Fn(&str) -> bool) -> Option<usize> {
    lines
        .iter()
        .enumerate()
        .skip(start + 1)
        .find(|&(_, &l)| is_end(l))
        .map(|(i, _)| i)
}

// ---------------------------------------------------------------------------
// DFT-D, unit cell, symmetry
// ---------------------------------------------------------------------------

fn parse_dftd<R: BufRead>(lines: &[&str], base: usize, r: &mut LineReader<R>) -> Dftd {
    let mut dftd = Dftd::default();
    for (i, &line) in lines.iter().enumerate() {
        let parts: Vec<&str> = line.split(':').collect();
        if let [key, val] = parts.as_slice() {
            let val = normalise_string(val);
            let value = if key.contains("Parameter") {
                match numbers_in(&val).first().copied().and_then(parse_f64) {
                    Some(v) => DftdValue::Number(v),
                    None => {
                        r.warn_at(base + i, format!("no number in DFT-D parameter {key:?}"));
                        continue;
                    }
                }
            } else {
                DftdValue::Text(val)
            };
            dftd.fields.insert(normalise_key(key), value);
        } else if let Some((sp, c6, r0)) = dftd_species_line(line) {
            dftd.species.insert(sp, DftdSpecies { c6, r0 });
        }
    }
    dftd
}

fn dftd_species_line(line: &str) -> Option<(String, f64, f64)> {
    let t = line.trim_start().strip_prefix('x')?.trim_start();
    let mut toks = t.split_whitespace();
    let sp = toks.next()?;
    if !is_species_token(sp) {
        return None;
    }
    let c6 = num(toks.next()?)?;
    let r0 = num(toks.next()?)?;
    Some((sp.to_owned(), c6, r0))
}

fn parse_unit_cell<R: BufRead>(lines: &[&str], base: usize, r: &mut LineReader<R>) -> CellInfo {
    let mut cell = CellInfo::default();
    let mut prop = Vec::new();
    for (i, &line) in lines.iter().enumerate() {
        let toks = numbers_in(line);
        let Some(vals) = nums(&toks) else {
            r.warn_at(
                base + i,
                format!("unparsable number in unit cell line {line:?}"),
            );
            continue;
        };
        match (toks.len(), vals.as_slice()) {
            (6, [a, b, c, d, e, f]) => {
                cell.real_lattice.push([*a, *b, *c]);
                cell.recip_lattice.push([*d, *e, *f]);
            }
            (2, [a, b]) => {
                if ["alpha", "beta", "gamma"]
                    .iter()
                    .any(|ang| line.contains(ang))
                {
                    cell.lattice_parameters.push(*a);
                    cell.cell_angles.push(*b);
                } else {
                    prop.push(*a);
                }
            }
            _ => {}
        }
    }
    cell.volume = prop.first().copied();
    cell.density_amu = prop.get(1).copied();
    cell.density_g = prop.get(2).copied();
    cell
}

/// Split `"1: C1, 1, 1"` into `("1", ["C1", "1", "1"])`.
fn split_code(val: &str) -> Option<(i64, Vec<String>)> {
    let (code, rest) = val.split_once(':')?;
    let parts = rest.split(',').map(|s| s.trim().to_owned()).collect();
    Some((parse_i64(code)?, parts))
}

fn parse_symmetry<R: BufRead>(
    lines: &[&str],
    base: usize,
    r: &mut LineReader<R>,
) -> (SymmetryReport, ConstraintsReport) {
    let mut sym = SymmetryReport::default();
    let mut con = ConstraintsReport::default();
    let mut i = 0;
    while let Some(&line) = lines.get(i) {
        if let Some((key, val)) = line.split_once('=') {
            let key = normalise_key(key);
            let val = normalise_string(val);
            if key == "maximum_deviation_from_symmetry" {
                sym.max_deviation = val.split_whitespace().next().and_then(parse_f64);
            } else if key.contains("number_of") {
                let stripped = key.split('_').skip(2).collect::<Vec<_>>().join("_");
                let value = parse_i64(&val);
                if key.contains("constraints") {
                    match (stripped.as_str(), value) {
                        ("ionic_constraints", Some(v)) => con.num_ionic_constraints = Some(v),
                        ("cell_constraints", Some(v)) => con.num_cell_constraints = Some(v),
                        _ => r.warn_at(base + i, format!("unexpected constraint count {line:?}")),
                    }
                } else if let Some(v) = value {
                    if stripped == "symmetry_operations" {
                        sym.num_symmetry_operations = Some(v);
                    }
                }
            } else if key.contains("point_group") {
                match split_code(&val).as_ref().map(|(id, p)| (*id, p.as_slice())) {
                    Some((id, [schoenflies, hm_short, hm_long])) => {
                        sym.point_group = Some(PointGroup {
                            id,
                            schoenflies: schoenflies.clone(),
                            hermann_mauguin: hm_short.clone(),
                            hermann_mauguin_full: hm_long.clone(),
                        });
                    }
                    _ => r.warn_at(base + i, format!("unparsable point group {val:?}")),
                }
            } else if key.contains("space_group") {
                match split_code(&val).as_ref().map(|(id, p)| (*id, p.as_slice())) {
                    Some((id, [international, hall])) => {
                        sym.space_group = Some(SpaceGroup {
                            id,
                            international: international.clone(),
                            hall: hall.clone(),
                        });
                    }
                    _ => r.warn_at(base + i, format!("unparsable space group {val:?}")),
                }
            }
            i += 1;
        } else if is_rotation_header(line) {
            match parse_symop(lines, i) {
                Some((op, next)) => {
                    sym.symop.push(op);
                    i = next;
                }
                None => {
                    r.warn_at(base + i, "truncated symmetry operation; skipped");
                    break;
                }
            }
        } else if line.contains("Cell is a supercell containing") {
            sym.n_primitives = numbers_in(line).first().copied().and_then(parse_i64);
            i += 1;
        } else if line.contains("Centre of mass") {
            con.com_constrained = Some(!line.contains("NOT"));
            i += 1;
        } else if line.contains("constraints.....") {
            let end = sub_block_end(lines, i, is_ionic_constraints_end);
            let last = end.unwrap_or(lines.len().saturating_sub(1));
            if end.is_none() {
                r.warn_at(base + i, "truncated ionic constraints block");
            }
            let mut ionic: Vec<AtomEntry<Vec<ThreeVector>>> =
                con.ionic_constraints.take().unwrap_or_default();
            for &sub in lines.iter().take(last + 1).skip(i) {
                if let Some((species, index, pos)) = constraint_row(sub) {
                    match ionic
                        .iter_mut()
                        .find(|e| e.species == species && e.index == index)
                    {
                        Some(entry) => entry.value.push(pos),
                        None => ionic.push(AtomEntry {
                            species,
                            index,
                            value: vec![pos],
                        }),
                    }
                }
            }
            con.ionic_constraints = Some(ionic);
            i = last + 1;
        } else if line.contains("Cell constraints are:") {
            con.cell_constraints = numbers_in(line)
                .into_iter()
                .map(parse_i64)
                .collect::<Option<Vec<i64>>>();
            i += 1;
        } else {
            i += 1;
        }
    }
    (sym, con)
}

fn is_rotation_header(line: &str) -> bool {
    let t = line.trim_start();
    let rest = t.trim_start_matches(|c: char| c.is_ascii_digit());
    rest.len() < t.len() && rest.trim_start().starts_with("rotation")
}

/// Parse one `N rotation` group starting at line `i`; returns the operation and the
/// index of the first line after it.
fn parse_symop(lines: &[&str], i: usize) -> Option<(SymOp, usize)> {
    let row = |k: usize| {
        lines
            .get(k)
            .and_then(|l| nums(&numbers_in(l)))
            .and_then(|v| <[f64; 3]>::try_from(v).ok())
    };
    let rotation = [row(i + 1)?, row(i + 2)?, row(i + 3)?];
    let displacement = row(i + 5)?;
    let mut k = i + 7;
    let mut symmetry_related = Vec::new();
    while let Some(line) = lines.get(k) {
        if line.trim().is_empty() {
            break;
        }
        if let Some((species, indices)) = line.split_once(':') {
            let species = species.trim();
            for tok in indices.split_whitespace() {
                let index = tok.parse::<usize>().ok()?;
                symmetry_related.push(AtomIndex::new(species, index));
            }
        }
        k += 1;
    }
    Some((
        SymOp {
            rotation,
            displacement,
            symmetry_related,
        },
        k + 1,
    ))
}

fn is_ionic_constraints_end(line: &str) -> bool {
    line.find("....")
        .is_some_and(|p| line.get(..p).is_some_and(|h| h.ends_with('x')))
}

fn constraint_row(line: &str) -> Option<(String, usize, ThreeVector)> {
    let toks: Vec<&str> = line.split_whitespace().collect();
    toks.windows(6).find_map(|w| {
        let [species, index, axis, a, b, c] = w else {
            return None;
        };
        if !is_species_token(species) || !matches!(*axis, "x" | "y" | "z") {
            return None;
        }
        Some((
            (*species).to_owned(),
            index.parse::<usize>().ok()?,
            [num(a)?, num(b)?, num(c)?],
        ))
    })
}

// ---------------------------------------------------------------------------
// Initial structure, velocities, spins
// ---------------------------------------------------------------------------

fn atom_vectors(lines: &[&str]) -> Vec<AtomEntry<ThreeVector>> {
    lines
        .iter()
        .filter_map(|l| find_atom_vec3(l))
        .map(|(species, index, value)| AtomEntry {
            species: species.to_owned(),
            index,
            value,
        })
        .collect()
}

/// Tokens of `line` with the byte offset just past each one.
fn token_ends(line: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    for (i, c) in line.char_indices() {
        match (c.is_whitespace(), start) {
            (true, Some(s)) => {
                out.push((i, line.get(s..i).unwrap_or("")));
                start = None;
            }
            (false, None) => start = Some(i),
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push((line.len(), line.get(s..).unwrap_or("")));
    }
    out
}

/// `  Sp  n  x  y  z   LABEL` (labelled fractional coordinates; the label follows the
/// z value after exactly five spaces).
fn labelled_row(line: &str) -> Option<(String, usize, ThreeVector, String)> {
    let spans = token_ends(line);
    for w in spans.windows(5) {
        let [(_, sp), (_, idx), (_, x), (_, y), (z_end, z)] = w else {
            continue;
        };
        if !is_species_token(sp) {
            continue;
        }
        let (Ok(index), Some(x), Some(y), Some(z)) = (idx.parse::<usize>(), num(x), num(y), num(z))
        else {
            continue;
        };
        let rest = line.get(*z_end..).unwrap_or("");
        if rest.chars().take(5).filter(|c| c.is_whitespace()).count() < 5 {
            continue;
        }
        let after = rest
            .char_indices()
            .nth(5)
            .map_or("", |(i, _)| rest.get(i..).unwrap_or(""));
        let label: String = after
            .chars()
            .take_while(|c| !c.is_whitespace())
            .take(8)
            .collect();
        return Some(((*sp).to_owned(), index, [x, y, z], label));
    }
    None
}

fn parse_labelled_positions(
    lines: &[&str],
) -> (Vec<AtomEntry<InitialPosition>>, Vec<AtomEntry<String>>) {
    let mut positions = Vec::new();
    let mut labels = Vec::new();
    for &line in lines {
        let Some((species, index, pos, label)) = labelled_row(line) else {
            continue;
        };
        let shown = if label.is_empty() {
            labels.push(AtomEntry {
                species: species.clone(),
                index,
                value: "NULL".to_owned(),
            });
            species
        } else {
            let display = format!("{species} [{label}]");
            labels.push(AtomEntry {
                species,
                index,
                value: label,
            });
            display
        };
        positions.push(AtomEntry {
            species: shown,
            index,
            value: InitialPosition::Plain(pos),
        });
    }
    (positions, labels)
}

/// `Sp [tag]` may span two tokens; returns the joined species and the next token index.
fn bracket_join(toks: &[&str], j: usize) -> Option<(String, usize)> {
    let sp = toks.get(j)?;
    if !is_species_token(sp) {
        return None;
    }
    match toks.get(j + 1) {
        Some(next) if next.starts_with('[') => Some((format!("{sp} {next}"), j + 2)),
        _ => Some(((*sp).to_owned(), j + 1)),
    }
}

/// `n  x y z  Sp [tag]  weight`
fn mixture_row_head(toks: &[&str]) -> Option<(String, usize, ThreeVector, f64)> {
    for (i, t) in toks.iter().enumerate() {
        let Ok(index) = t.parse::<usize>() else {
            continue;
        };
        let Some(pos) = toks
            .get(i + 1..i + 4)
            .and_then(nums)
            .and_then(|v| <[f64; 3]>::try_from(v).ok())
        else {
            continue;
        };
        let Some((spec, next)) = bracket_join(toks, i + 4) else {
            continue;
        };
        let Some(weight) = toks.get(next).and_then(|w| num(w)) else {
            continue;
        };
        return Some((spec, index, pos, weight));
    }
    None
}

fn parse_mixture_positions(lines: &[&str]) -> Vec<AtomEntry<InitialPosition>> {
    let mut out = Vec::new();
    let mut current: Option<(usize, ThreeVector)> = None;
    for &line in lines {
        let toks: Vec<&str> = line.split_whitespace().collect();
        if let Some((species, index, pos, weight)) = mixture_row_head(&toks) {
            current = Some((index, pos));
            out.push(AtomEntry {
                species,
                index,
                value: InitialPosition::Mixture { pos, weight },
            });
            continue;
        }
        let Some((index, pos)) = current else {
            continue;
        };
        for j in 0..toks.len() {
            let Some((species, next)) = bracket_join(&toks, j) else {
                continue;
            };
            let Some(weight) = toks.get(next).and_then(|w| num(w)) else {
                continue;
            };
            out.push(AtomEntry {
                species,
                index,
                value: InitialPosition::Mixture { pos, weight },
            });
            break;
        }
    }
    out
}

fn parse_supercell(line: &str) -> Option<ThreeByThreeMatrix> {
    let toks = numbers_in(line);
    let vals = nums(&toks)?;
    let [a, b, c, d, e, f, g, h, i] = <[f64; 9]>::try_from(vals).ok()?;
    Some([[a, b, c], [d, e, f], [g, h, i]])
}

/// `| Sp  n  spin  magmom  T/F |`
fn spin_row(line: &str) -> Option<(String, usize, InitialSpin)> {
    let t = line.trim().strip_prefix('|')?;
    let toks: Vec<&str> = t.split_whitespace().collect();
    let [sp, idx, spin, magmom, fix, ..] = toks.as_slice() else {
        return None;
    };
    if !is_species_token(sp) {
        return None;
    }
    let fix = match fix.trim_end_matches('|') {
        "T" => true,
        "F" => false,
        _ => return None,
    };
    Some((
        (*sp).to_owned(),
        idx.parse::<usize>().ok()?,
        InitialSpin {
            spin: num(spin)?,
            magmom: num(magmom)?,
            fix,
        },
    ))
}

fn parse_initial_spins(lines: &[&str]) -> Vec<AtomEntry<InitialSpin>> {
    lines
        .iter()
        .filter_map(|l| spin_row(l))
        .map(|(species, index, value)| AtomEntry {
            species,
            index,
            value,
        })
        .collect()
}

// ---------------------------------------------------------------------------
// k-points
// ---------------------------------------------------------------------------

fn parse_kpoints_spec(lines: &[&str]) -> KPoints {
    let mut kp = KPoints::default();
    for &line in lines {
        if line.contains("MP grid size") {
            let vals: Option<Vec<i64>> = numbers_in(line).into_iter().map(parse_i64).collect();
            kp.kpoint_mp_grid = vals.and_then(|v| <[i64; 3]>::try_from(v).ok());
        } else if line.contains("offset") {
            let vals = nums(&numbers_in(line));
            kp.kpoint_mp_offset = vals.and_then(|v| <[f64; 3]>::try_from(v).ok());
        } else if line.contains("Number of kpoints") {
            kp.num_kpoints = numbers_in(line).first().copied().and_then(parse_i64);
        }
    }
    kp
}

fn parse_kpoints_list(lines: &[&str]) -> KPoints {
    let mut points = Vec::new();
    for &line in lines {
        let Some(inner) = line
            .trim()
            .strip_prefix('+')
            .and_then(|s| s.strip_suffix('+'))
        else {
            continue;
        };
        let toks: Vec<&str> = inner.split_whitespace().collect();
        let [idx, qx, qy, _qz, wt] = toks.as_slice() else {
            continue;
        };
        if idx.len() != 1 || !is_digits(idx) {
            continue;
        }
        let (Some(qx), Some(qy), Some(wt)) = (num(qx), num(qy), num(wt)) else {
            continue;
        };
        // Upstream builds `qpt` from `(qx, qy, qx)`, not `(qx, qy, qz)`. The upstream
        // test suite pins this, so it is reproduced here rather than silently fixed.
        points.push(KPoint {
            qpt: [qx, qy, qx],
            weight: wt,
        });
    }
    let num_kpoints = i64::try_from(points.len()).ok();
    KPoints {
        points: Some(points),
        num_kpoints,
        ..KPoints::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn otfg_string_with_beta_radius() {
        let info = parse_pspot_string("3|1.8|1.8|0.6|12|14|16|30U:40:31:32(qc=7)").unwrap();
        assert_eq!(info.local_channel, 3.0);
        assert_eq!(info.beta_radius, Some(1.8));
        assert_eq!(info.r_inner, Some(0.6));
        assert_eq!(info.flags.as_deref(), Some(&["qc=7".to_owned()][..]));
        assert_eq!(info.beta_function_string, "30U:40:31:32");
        assert_eq!(info.beta_functions.len(), 4);
    }

    #[test]
    fn otfg_string_without_beta_radius() {
        let info = parse_pspot_string("2|1.6|7|8|9|30:31").unwrap();
        assert_eq!(info.beta_radius, None);
        assert_eq!(info.coarse, 7.0);
        assert_eq!(info.fine, 9.0);
        assert_eq!(info.beta_function_string, "30:31");
    }

    #[test]
    fn report_detail_line_needs_leading_string() {
        let line = "2|1.6|7|8|9|30:31";
        let detail = pspot_full_line(line).unwrap();
        assert_eq!(detail.coarse, 7.0);
        assert!(pspot_full_line("| 2|1.6|7|8|9|30:31 |").is_none());
    }

    #[test]
    fn otfg_projector_suffixes() {
        let bf = parse_beta_function("31U2.1U+1.1@0.5").unwrap();
        assert_eq!(bf.projectors.len(), 2);
        assert_eq!(bf.projectors[0].beta_rc, Some(2.1));
        assert_eq!(bf.projectors[1].beta_e, Some(1.1));
        assert_eq!(bf.projectors[1].beta_delta, Some(0.5));
        assert_eq!(bf.shell, "p");
    }

    #[test]
    fn loc_channel_and_pair_values() {
        assert!(parse_pair_value("*    r   8.5125   8.5125   A   * <--   LJ", 4).is_some());
        let v = parse_pair_value("*    l   1.0000000000   * <--   SW", 1).unwrap();
        assert_eq!(v.typ, "SW");
        assert_eq!(v.label, "l");
        assert_eq!(v.params, vec![1.0]);
        assert_eq!(two_body_pairs("*  H  -H   He -He  *").len(), 2);
    }

    #[test]
    fn headers() {
        assert!(is_pair_params_header(
            "SR ************************     PairParams     ************************"
        ));
        assert!(!is_pair_params_header("PairParams"));
        assert!(is_kpoint_list_header(
            "     +  Number       Fractional coordinates        Weight  +"
        ));
        assert_eq!(tss_mode("   x   Reactant   x"), Some(true));
        assert_eq!(
            dedlne_value(" finite basis dEtot/dlog(Ecut) = -0.749584eV"),
            Some(-0.749584)
        );
    }
}
