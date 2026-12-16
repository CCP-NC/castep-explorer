//! `.cell` and `.param` files: `%block ... %endblock` sections plus `key : value` lines.
//!
//! Block names and keys are case-insensitive and lower-cased. Comments start with
//! `#`, `!` or `;`. Blocks with a known layout are parsed into typed structs
//! ([`CellData`] fields); other blocks are kept generically as [`GeneralBlock`].

use std::collections::BTreeMap;
use std::io::BufRead;

use serde::{Deserialize, Serialize};

use crate::error::{ParseError, ParseOptions, ParseOutput};
use crate::num::parse_usize;
use crate::reader::LineReader;
use crate::types::{ThreeByThreeMatrix, ThreeVector};

const SHELLS: [&str; 4] = ["s", "p", "d", "f"];
const PROJ_TYPES: &str = "UNGHLP";

/// A value from a `key : value` line or a generic block entry.
///
/// Untagged: serialises as the bare JSON value. Numbers are typed by their
/// spelling (`5` is [`Int`](Self::Int), `5.0`, `1e-3` and `5/2` are
/// [`Float`](Self::Float)). `T`, `True`, `F` and `False` in any case are [`Bool`](Self::Bool).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
#[serde(untagged)]
pub enum ParamValue {
    Bool(bool),
    Int(i64),
    Float(f64),
    /// Any other text, trimmed.
    Str(String),
    /// A number (or list of numbers) followed by a unit, e.g. `cut_off_energy : 500 eV`.
    Quantity(Quantity),
    /// Several whitespace-separated values, e.g. `kpoints_mp_grid : 2 2 2`.
    List(Vec<ParamValue>),
    /// A `%block` that has no dedicated parser.
    Block(GeneralBlock),
}

/// A value together with its unit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct Quantity {
    /// The numeric part: a single number or a [`ParamValue::List`] of numbers.
    pub value: Box<ParamValue>,
    /// Unit exactly as written in the file (e.g. `eV`).
    pub unit: String,
}

/// A `%block` without a dedicated parser.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct GeneralBlock {
    /// Text line found in the block (e.g. `ang`), last one wins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub units: Option<String>,
    /// Rows of purely numeric values, in file order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data: Vec<Vec<f64>>,
    /// `Species value` lines, keyed by species. Upstream stores these under `data`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub props: BTreeMap<String, ParamValue>,
}

/// Contents of a `.cell` file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct CellData {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lattice_cart: Option<LatticeCart>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub positions_abs: Option<Vec<AtomPosition>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub positions_abs_intermediate: Option<Vec<AtomPosition>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub positions_abs_product: Option<Vec<AtomPosition>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub positions_aspectral_intermediate: Option<Vec<AtomPosition>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub positions_aspectral_product: Option<Vec<AtomPosition>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub positions_frac: Option<Vec<AtomPosition>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub positions_frac_intermediate: Option<Vec<AtomPosition>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub positions_frac_product: Option<Vec<AtomPosition>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ionic_constraints: Option<Vec<IonicConstraint>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonlinear_constraints: Option<Vec<NonLinearConstraint>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub species_pot: Option<Vec<SpeciesPot>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sedc_custom_params: Option<SedcParams>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hubbard_u: Option<HubbardU>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symmetry_ops: Option<Vec<SymmetryOp>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xc_definition: Option<XcDefinition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub devel_code: Option<BTreeMap<String, DevelEntry>>,
    /// Every other `key : value` pair and generic block, keyed by lower-cased name.
    #[serde(flatten)]
    pub params: BTreeMap<String, ParamValue>,
}

/// Contents of a `.param` file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct ParamData {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub devel_code: Option<BTreeMap<String, DevelEntry>>,
    /// Every `key : value` pair, keyed by lower-cased name.
    #[serde(flatten)]
    pub params: BTreeMap<String, ParamValue>,
}

/// `%block lattice_cart`: three lattice vectors.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct LatticeCart {
    /// Units line such as `ang` (absent when not given).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub units: Option<String>,
    /// Lattice vectors as rows, in the given units.
    pub data: ThreeByThreeMatrix,
}

/// One atom from a `%block positions_*`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct AtomPosition {
    /// Element symbol as written.
    pub species: String,
    /// 1-based count of this species within the block.
    pub index: usize,
    /// Units, only for `positions_abs` blocks (defaults to `Ang`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub units: Option<String>,
    /// Position, fractional for `*_frac*` blocks and absolute otherwise.
    pub pos: ThreeVector,
    /// Spin in units of hbar/2 (`Spin = 5/2` gives `2.5`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spin: Option<f64>,
    /// VCA mixture index from `MIXTURE:(index weight)`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mix_index: Option<usize>,
    /// VCA mixture weight from `MIXTURE:(index weight)`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<f64>,
}

/// `%block ionic_constraints` entries for one atom.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct IonicConstraint {
    pub species: String,
    pub index: usize,
    /// One constraint vector per line in the file.
    pub vectors: Vec<ThreeVector>,
}

/// One line of `%block nonlinear_constraints`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct NonLinearConstraint {
    /// Constraint kind, the first word of the line (e.g. `distance`, `bend`, `torsion`).
    pub key: String,
    pub atoms: Vec<AtomVector>,
}

/// An atom followed by three numbers inside a nonlinear constraint.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct AtomVector {
    pub species: String,
    pub index: usize,
    pub vector: ThreeVector,
}

/// One line of `%block species_pot`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct SpeciesPot {
    /// Element, or `None` for a default potential given without a species.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub species: Option<String>,
    pub potential: PotentialSpec,
}

/// A pseudopotential: a file name, or a parsed PSPot definition string.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
#[serde(untagged)]
pub enum PotentialSpec {
    PsPot(Box<PsPotString>),
    /// Potential file name, kept verbatim.
    File(String),
}

/// Components of a CASTEP PSPot definition string such as `2|1.5|1.8|2.1|2.4|2.8|`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct PsPotString {
    /// Whether a `[` testing block was present.
    pub print: bool,
    /// Whether a `-` polynomial-fit marker precedes the first `|`.
    pub poly_fit: bool,
    /// Original string.
    pub string: String,
    /// Local potential energy (Ha), from `energy=` before the local channel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_energy: Option<f64>,
    /// Local channel angular momentum.
    pub local_channel: u32,
    /// Core radius (bohr).
    pub core_radius: f64,
    /// Beta radius (bohr), present only with a separate `r_inner`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beta_radius: Option<f64>,
    /// Inner radius (bohr) accompanying `beta_radius`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r_inner: Option<f64>,
    /// Coarse grid radius (bohr).
    pub coarse: f64,
    /// Medium grid radius (bohr).
    pub medium: f64,
    /// Fine grid radius (bohr).
    pub fine: f64,
    /// Shells listed inside `{...}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adjustment: Option<Vec<String>>,
    /// Shells listed inside `[...]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub testing: Option<Vec<String>>,
    /// Items listed inside `(...)`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flags: Option<Vec<String>>,
    /// Text left after the radii, before splitting into beta functions.
    pub beta_function_string: String,
    pub beta_functions: Vec<BetaFunction>,
}

/// One `:`-separated beta function group of a PSPot string.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct BetaFunction {
    /// Principal quantum number.
    pub orbital: u32,
    /// Shell letter (`s`, `p`, `d`, `f`).
    pub shell: String,
    /// Shell index into `s`, `p`, `d`, `f` (0-3).
    pub shell_ind: usize,
    pub projectors: Vec<Projector>,
}

/// One projector such as `U2.1` or `U+1.1@0.5`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct Projector {
    /// Projector type letter (`U`, `N`, `G`, `H`, `L` or `P`).
    pub r#type: String,
    /// Cut-off radius, the number right after the type letter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beta_rc: Option<f64>,
    /// Energy after `+`, `-` or `=`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beta_e: Option<f64>,
    /// Delta after `@`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beta_delta: Option<f64>,
}

/// `%block sedc_custom_params`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct SedcParams {
    pub units: SedcUnits,
    /// One entry per species line, in file order.
    pub species: Vec<SedcSpecies>,
}

/// Units of a semi-empirical dispersion correction block (defaults `eV`, `Ang`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct SedcUnits {
    pub energy: String,
    pub distance: String,
}

/// Dispersion parameters for one species.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct SedcSpecies {
    pub species: String,
    pub values: BTreeMap<String, ParamValue>,
}

/// `%block hubbard_u`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct HubbardU {
    /// Energy units (default `eV`).
    pub units: String,
    pub atoms: Vec<HubbardAtom>,
}

/// Hubbard parameters for one species, or one atom when `index` is given.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct HubbardAtom {
    pub species: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<usize>,
    /// Keys such as `U` or `J`, as written.
    pub values: BTreeMap<String, ParamValue>,
}

/// One symmetry operation: a 3x3 rotation `r` and a fractional translation `t`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct SymmetryOp {
    pub r: ThreeByThreeMatrix,
    pub t: ThreeVector,
}

/// `%block xc_definition`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct XcDefinition {
    pub params: XcParams,
    /// Functional coefficients, keyed by normalised name.
    pub xc: BTreeMap<String, f64>,
}

/// Non-linear core correction parameters from `xc_definition`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct XcParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nlxc_screening_length: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nlxc_screening_function: Option<String>,
    /// `ON`/`OFF` in the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nlxc_ppd_int: Option<bool>,
    /// `ON`/`OFF` in the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nlxc_divergence_corr: Option<bool>,
}

/// One entry of `%block devel_code`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
#[serde(untagged)]
pub enum DevelEntry {
    /// A `NAME: key=value ... :endNAME` sub-block. Bare words are under `data`.
    Block(BTreeMap<String, ParamValue>),
    /// A `key=value` pair.
    Value(ParamValue),
    /// A bare word with no value. Serialises as `null`.
    Absent,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Cell,
    Param,
}

/// Warnings collected while parsing a block: (line, message). `None` means unknown line.
type Notes = Vec<(Option<usize>, String)>;

fn parse_document<R: BufRead>(r: &mut LineReader<R>, kind: Kind) -> Result<CellData, ParseError> {
    let mut data = CellData::default();
    while let Some(line) = r.next_line()? {
        let line = line.to_owned();
        let code = strip_comment(&line);
        if is_block_start(code) {
            let header_line = r.line_number();
            let name = code.split_whitespace().nth(1).map(str::to_lowercase);
            let (lines, closed) = read_block(r)?;
            let Some(name) = name else {
                r.warn_at(header_line, "%block without a name");
                continue;
            };
            if !closed {
                r.warn_at(
                    header_line,
                    format!("%block {name} has no %endblock; kept the lines read so far"),
                );
            }
            let body = body_lines(&lines);
            let mut notes = Notes::new();
            dispatch(&mut data, kind, &name, &body, &mut notes);
            for (n, msg) in notes {
                match n {
                    Some(n) => r.warn_at(n, msg),
                    None => r.warn(msg),
                }
            }
        } else if let Some((key, value)) = parse_kv(code.trim()) {
            match value {
                Some(v) => {
                    data.params.insert(key, v);
                }
                None => r.warn(format!("could not parse value of '{key}'")),
            }
        } else {
            let trimmed = code.trim();
            if !trimmed.is_empty() {
                if trimmed.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
                    && trimmed.chars().all(is_ident)
                {
                    data.params
                        .insert(normalise_key(trimmed), ParamValue::Bool(true));
                } else {
                    r.warn(format!("unrecognised line: {trimmed}"));
                }
            }
        }
    }
    Ok(data)
}

fn dispatch(
    data: &mut CellData,
    kind: Kind,
    name: &str,
    body: &[(usize, String)],
    notes: &mut Notes,
) {
    let cell = kind == Kind::Cell;
    match name {
        "devel_code" => data.devel_code = Some(parse_devel(body)),
        "lattice_cart" if cell => data.lattice_cart = parse_lattice(body, notes),
        "positions_abs" if cell => data.positions_abs = Some(parse_positions(body, true, notes)),
        "positions_abs_intermediate" | "positions_abs_product" if cell => {
            let positions = Some(parse_positions(body, false, notes));
            if name == "positions_abs_intermediate" {
                data.positions_abs_intermediate = positions;
            } else {
                data.positions_abs_product = positions;
            }
        }
        "positions_frac" if cell => data.positions_frac = Some(parse_positions(body, false, notes)),
        "positions_frac_intermediate" if cell => {
            data.positions_frac_intermediate = Some(parse_positions(body, false, notes));
        }
        "positions_frac_product" if cell => {
            data.positions_frac_product = Some(parse_positions(body, false, notes));
        }
        "positions_aspectral_intermediate" if cell => {
            data.positions_aspectral_intermediate = Some(parse_positions(body, false, notes));
        }
        "positions_aspectral_product" if cell => {
            data.positions_aspectral_product = Some(parse_positions(body, false, notes));
        }
        "ionic_constraints" if cell => data.ionic_constraints = Some(parse_ionic(body, notes)),
        "nonlinear_constraints" if cell => {
            data.nonlinear_constraints = Some(parse_nonlinear(body, notes));
        }
        "species_pot" if cell => data.species_pot = Some(parse_species_pot(body, notes)),
        "sedc_custom_params" if cell => data.sedc_custom_params = Some(parse_sedc(body, notes)),
        "hubbard_u" if cell => data.hubbard_u = Some(parse_hubbard(body, notes)),
        "symmetry_ops" if cell => data.symmetry_ops = Some(parse_symops(body, notes)),
        "xc_definition" if cell => data.xc_definition = Some(parse_xc(body, notes)),
        _ => {
            data.params
                .insert(name.to_owned(), ParamValue::Block(parse_general(body)));
        }
    }
}

/// Consume lines up to (and excluding) the next `%endblock`. Returns the lines
/// with their numbers and whether the block was closed.
fn read_block<R: BufRead>(
    r: &mut LineReader<R>,
) -> Result<(Vec<(usize, String)>, bool), ParseError> {
    let mut lines = Vec::new();
    while let Some(line) = r.next_line()? {
        if is_block_end(line) {
            return Ok((lines, true));
        }
        let text = line.to_owned();
        lines.push((r.line_number(), text));
    }
    Ok((lines, false))
}

/// Comment-stripped, trimmed, non-empty block lines.
fn body_lines(lines: &[(usize, String)]) -> Vec<(usize, String)> {
    lines
        .iter()
        .filter_map(|(n, l)| {
            let code = strip_comment(l).trim();
            (!code.is_empty()).then(|| (*n, code.to_owned()))
        })
        .collect()
}

fn strip_comment(line: &str) -> &str {
    match line.find(['#', '!', ';']) {
        Some(i) => line.get(..i).unwrap_or(""),
        None => line,
    }
}

fn is_block_start(code: &str) -> bool {
    code.trim_start()
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("%block "))
}

fn is_block_end(raw: &str) -> bool {
    raw.trim_start()
        .get(..9)
        .is_some_and(|p| p.eq_ignore_ascii_case("%endblock"))
}

fn single_token(s: &str) -> bool {
    s.split_whitespace().count() == 1
}

fn is_species(tok: &str) -> bool {
    let (base, tag) = match tok.split_once(':') {
        Some((b, t)) => (b, Some(t)),
        None => (tok, None),
    };
    if let Some(t) = tag {
        if t.is_empty() || !t.chars().all(|c| c.is_ascii_graphic()) {
            return false;
        }
    }
    let mut cs = base.chars();
    matches!(cs.next(), Some(c) if c.is_ascii_uppercase())
        && base.len() <= 3
        && cs.all(|c| c.is_ascii_lowercase())
}

fn is_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Python's `normalise_key`: non-alphanumerics become `_`, lower-cased.
fn normalise_key(s: &str) -> String {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("_")
        .to_lowercase()
}

/// Parse a single number token: integer, float (including exponent) or `a/b` ratio.
fn parse_number(tok: &str) -> Option<ParamValue> {
    if let Some((a, b)) = tok.split_once('/') {
        let (a, b) = (a.parse::<i64>().ok()?, b.parse::<i64>().ok()?);
        if b == 0 {
            return None;
        }
        return Some(ParamValue::Float(a as f64 / b as f64));
    }
    if !tok
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.' | b'e' | b'E'))
    {
        return None;
    }
    if tok.bytes().any(|b| matches!(b, b'.' | b'e' | b'E')) {
        tok.parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .map(ParamValue::Float)
    } else {
        tok.parse::<i64>().ok().map(ParamValue::Int)
    }
}

fn num_f64(tok: &str) -> Option<f64> {
    match parse_number(tok)? {
        ParamValue::Int(i) => Some(i as f64),
        ParamValue::Float(f) => Some(f),
        _ => None,
    }
}

fn is_bool_word(v: &str) -> Option<bool> {
    if ["t", "true"].iter().any(|w| v.eq_ignore_ascii_case(w)) {
        Some(true)
    } else if ["f", "false"].iter().any(|w| v.eq_ignore_ascii_case(w)) {
        Some(false)
    } else {
        None
    }
}

/// Type a value string. `None` for text that starts like a number but is not one.
fn classify(raw: &str) -> Option<ParamValue> {
    let v = raw.trim();
    let first = v.chars().next()?;
    if first.is_ascii_digit() || matches!(first, '+' | '-' | '.') {
        let mut values = Vec::new();
        let mut tokens = v.split_whitespace().peekable();
        while let Some(tok) = tokens.peek() {
            match parse_number(tok) {
                Some(x) => values.push(x),
                None => break,
            }
            tokens.next();
        }
        let rest: Vec<&str> = tokens.collect();
        let value = match values.len() {
            0 => return None,
            1 => values.pop()?,
            _ => ParamValue::List(values),
        };
        match rest.as_slice() {
            [] => Some(value),
            [unit] => Some(ParamValue::Quantity(Quantity {
                value: Box::new(value),
                unit: (*unit).to_owned(),
            })),
            _ => None,
        }
    } else if let Some(b) = is_bool_word(v) {
        Some(ParamValue::Bool(b))
    } else {
        Some(ParamValue::Str(v.to_owned()))
    }
}

/// Like [`classify`] but never fails: unparseable text is kept as a string.
fn value_of(raw: &str) -> ParamValue {
    classify(raw).unwrap_or_else(|| ParamValue::Str(raw.trim().to_owned()))
}

/// `key : value`, `key = value` or `key value` (key starts with a letter or `_`).
/// Returns `None` if the line is not a key/value line at all.
fn parse_kv(code: &str) -> Option<(String, Option<ParamValue>)> {
    let s = code.trim_start();
    if !s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
        return None;
    }
    let key_len = s
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
        .count();
    let key = s.get(..key_len)?;
    let rest = s.get(key_len..)?;
    let trimmed = rest.trim_start();
    let value = if let Some(v) = trimmed.strip_prefix([':', '=']) {
        v
    } else if rest.starts_with([' ', '\t']) {
        trimmed
    } else {
        return None;
    };
    Some((key.to_ascii_lowercase(), classify(value)))
}

/// Pairs `key:value` / `key: value` in a token list, as upstream's `COLON_SEP_RE`.
fn colon_pairs(toks: &[&str]) -> Vec<(String, ParamValue)> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(tok) = toks.get(i) {
        i += 1;
        let Some((k, v)) = tok.split_once(':') else {
            continue;
        };
        if k.is_empty() {
            continue;
        }
        let raw = if v.is_empty() {
            match toks.get(i) {
                Some(next) => {
                    i += 1;
                    *next
                }
                None => break,
            }
        } else {
            v
        };
        out.push((k.to_owned(), value_of(raw)));
    }
    out
}

fn parse_lattice(body: &[(usize, String)], notes: &mut Notes) -> Option<LatticeCart> {
    let mut units = None;
    let mut rows: Vec<ThreeVector> = Vec::new();
    for (n, line) in body {
        let toks: Vec<&str> = line.split_whitespace().collect();
        let nums: Option<Vec<f64>> = toks.iter().map(|t| num_f64(t)).collect();
        match nums {
            Some(v) => match v.as_slice() {
                [a, b, c] => rows.push([*a, *b, *c]),
                _ => notes.push((
                    Some(*n),
                    format!("lattice_cart row has {} values, need 3", v.len()),
                )),
            },
            None => units = Some(line.clone()),
        }
    }
    match rows.as_slice() {
        [a, b, c] => Some(LatticeCart {
            units,
            data: [*a, *b, *c],
        }),
        _ => {
            notes.push((
                None,
                format!("lattice_cart needs 3 rows, found {}", rows.len()),
            ));
            None
        }
    }
}

/// Species symbol, 1-based count, then three coordinates; `None` if the line is not one.
fn parse_position_line(line: &str) -> Option<(String, ThreeVector)> {
    let toks: Vec<&str> = line.split_whitespace().collect();
    let (spec, coords) = toks.split_first()?;
    if !is_species(spec) {
        return None;
    }
    match coords {
        [a, b, c, ..] => Some(((*spec).to_owned(), [num_f64(a)?, num_f64(b)?, num_f64(c)?])),
        _ => None,
    }
}

/// `Spin = 5/2`, `spin=2`, `magmom : 1.0` (case-insensitive).
fn spin_value(line: &str) -> Option<f64> {
    let lower = line.to_ascii_lowercase();
    let (pos, kw_len) = [("spin", 4usize), ("magmom", 6)]
        .iter()
        .filter_map(|(k, l)| lower.find(k).map(|p| (p, *l)))
        .min()?;
    let after = lower
        .get(pos + kw_len..)?
        .trim_start()
        .strip_prefix(['=', ' ', ':', '\t'])?
        .trim_start();
    let tok: String = after
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | '/' | 'e'))
        .collect();
    num_f64(&tok)
}

/// `MIXTURE:(index weight)` (case-insensitive).
fn mixture_value(line: &str) -> Option<(usize, f64)> {
    let lower = line.to_ascii_lowercase();
    let after = lower.get(lower.find("mixture")? + "mixture".len()..)?;
    let inner = after
        .strip_prefix(['=', ' ', ':', '\t'])?
        .strip_prefix('(')?;
    let inner = inner.get(..inner.find(')')?)?;
    let toks: Vec<&str> = inner.split_whitespace().collect();
    match toks.as_slice() {
        [m, r] => Some((parse_usize(m)?, num_f64(r)?)),
        _ => None,
    }
}

fn parse_positions(
    body: &[(usize, String)],
    absolute: bool,
    notes: &mut Notes,
) -> Vec<AtomPosition> {
    let mut lines = body;
    let mut units = None;
    if let Some(((_, first), tail)) = body.split_first() {
        if single_token(first) {
            if absolute {
                units = Some(first.clone());
            }
            lines = tail;
        }
    }
    if absolute && units.is_none() {
        units = Some("Ang".to_owned());
    }
    let mut out = Vec::new();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for (n, line) in lines {
        let Some((species, pos)) = parse_position_line(line) else {
            notes.push((Some(*n), format!("unrecognised positions line: {line}")));
            continue;
        };
        let count = counts.entry(species.clone()).or_insert(0);
        *count += 1;
        let mixture = mixture_value(line);
        out.push(AtomPosition {
            species,
            index: *count,
            units: units.clone(),
            pos,
            spin: spin_value(line),
            mix_index: mixture.map(|m| m.0),
            weight: mixture.map(|m| m.1),
        });
    }
    out
}

/// `<n> Species index x y z` where `n` is a single digit.
fn ionic_row(toks: &[&str]) -> Option<(String, usize, ThreeVector)> {
    match toks {
        [c, sp, idx, x, y, z, ..]
            if c.len() == 1 && c.bytes().all(|b| b.is_ascii_digit()) && is_species(sp) =>
        {
            Some((
                (*sp).to_owned(),
                parse_usize(idx)?,
                [num_f64(x)?, num_f64(y)?, num_f64(z)?],
            ))
        }
        _ => None,
    }
}

fn parse_ionic(body: &[(usize, String)], notes: &mut Notes) -> Vec<IonicConstraint> {
    let mut out: Vec<IonicConstraint> = Vec::new();
    for (n, line) in body {
        let toks: Vec<&str> = line.split_whitespace().collect();
        let Some((species, index, vector)) = ionic_row(&toks) else {
            notes.push((
                Some(*n),
                format!("unrecognised ionic_constraints line: {line}"),
            ));
            continue;
        };
        match out
            .iter_mut()
            .find(|e| e.species == species && e.index == index)
        {
            Some(entry) => entry.vectors.push(vector),
            None => out.push(IonicConstraint {
                species,
                index,
                vectors: vec![vector],
            }),
        }
    }
    out
}

fn atom_vector(toks: &[&str]) -> Option<AtomVector> {
    match toks {
        [sp, idx, x, y, z] if is_species(sp) => Some(AtomVector {
            species: (*sp).to_owned(),
            index: parse_usize(idx)?,
            vector: [num_f64(x)?, num_f64(y)?, num_f64(z)?],
        }),
        _ => None,
    }
}

fn parse_nonlinear(body: &[(usize, String)], notes: &mut Notes) -> Vec<NonLinearConstraint> {
    let mut out = Vec::new();
    for (n, line) in body {
        let toks: Vec<&str> = line.split_whitespace().collect();
        let Some((key, rest)) = toks.split_first().filter(|(_, r)| !r.is_empty()) else {
            notes.push((
                Some(*n),
                format!("unrecognised nonlinear_constraints line: {line}"),
            ));
            continue;
        };
        let mut atoms = Vec::new();
        let mut i = 0;
        while i < rest.len() {
            if let Some(atom) = rest.get(i..i + 5).and_then(atom_vector) {
                atoms.push(atom);
                i += 5;
            } else {
                i += 1;
            }
        }
        out.push(NonLinearConstraint {
            key: (*key).to_owned(),
            atoms,
        });
    }
    out
}

fn parse_hubbard(body: &[(usize, String)], notes: &mut Notes) -> HubbardU {
    let mut units = "eV".to_owned();
    let mut lines = body;
    if let Some(((_, first), tail)) = body.split_first() {
        if single_token(first) {
            units = first.clone();
            lines = tail;
        }
    }
    let mut atoms = Vec::new();
    for (n, line) in lines {
        let toks: Vec<&str> = line.split_whitespace().collect();
        let Some((sp, rest)) = toks.split_first() else {
            continue;
        };
        if !is_species(sp) {
            notes.push((Some(*n), format!("unrecognised hubbard_u line: {line}")));
            continue;
        }
        let (index, rest) = match rest.split_first() {
            Some((i, r)) if parse_usize(i).is_some() => (parse_usize(i), r),
            _ => (None, rest),
        };
        atoms.push(HubbardAtom {
            species: (*sp).to_owned(),
            index,
            values: colon_pairs(rest).into_iter().collect(),
        });
    }
    HubbardU { units, atoms }
}

fn parse_sedc(body: &[(usize, String)], notes: &mut Notes) -> SedcParams {
    let mut units = SedcUnits {
        energy: "eV".to_owned(),
        distance: "Ang".to_owned(),
    };
    let mut lines = body;
    if let Some(((_, first), tail)) = body.split_first() {
        if let [energy, distance] = first.split_whitespace().collect::<Vec<_>>().as_slice() {
            units = SedcUnits {
                energy: (*energy).to_owned(),
                distance: (*distance).to_owned(),
            };
            lines = tail;
        }
    }
    let mut species = Vec::new();
    for (n, line) in lines {
        match line.split_once(char::is_whitespace) {
            Some((spec, rest)) => {
                let toks: Vec<&str> = rest.split_whitespace().collect();
                species.push(SedcSpecies {
                    species: spec.to_owned(),
                    values: colon_pairs(&toks).into_iter().collect(),
                });
            }
            None => notes.push((
                Some(*n),
                format!("unrecognised sedc_custom_params line: {line}"),
            )),
        }
    }
    SedcParams { units, species }
}

fn parse_symops(body: &[(usize, String)], notes: &mut Notes) -> Vec<SymmetryOp> {
    let mut rows: Vec<ThreeVector> = Vec::new();
    for (n, line) in body {
        let nums: Option<Vec<f64>> = line.split_whitespace().map(num_f64).collect();
        match nums.as_deref() {
            Some([a, b, c]) => rows.push([*a, *b, *c]),
            _ => notes.push((Some(*n), format!("unrecognised symmetry_ops line: {line}"))),
        }
    }
    let mut out = Vec::new();
    for chunk in rows.chunks(4) {
        match chunk {
            [a, b, c, t] => out.push(SymmetryOp {
                r: [*a, *b, *c],
                t: *t,
            }),
            _ => notes.push((
                None,
                format!("incomplete symmetry operation ({} rows)", chunk.len()),
            )),
        }
    }
    out
}

fn parse_xc(body: &[(usize, String)], notes: &mut Notes) -> XcDefinition {
    let mut def = XcDefinition::default();
    for (n, line) in body {
        let Some((key, val)) = line.split_once(char::is_whitespace) else {
            notes.push((Some(*n), format!("unrecognised xc_definition line: {line}")));
            continue;
        };
        let key = normalise_key(key);
        let val = val.trim();
        match key.as_str() {
            "nlxc_screening_function" => def.params.nlxc_screening_function = Some(val.to_owned()),
            "nlxc_ppd_int" => def.params.nlxc_ppd_int = Some(val.eq_ignore_ascii_case("on")),
            "nlxc_divergence_corr" => {
                def.params.nlxc_divergence_corr = Some(val.eq_ignore_ascii_case("on"));
            }
            _ => match num_f64(val) {
                Some(v) if key == "nlxc_screening_length" => {
                    def.params.nlxc_screening_length = Some(v);
                }
                Some(v) => {
                    def.xc.insert(key, v);
                }
                None => notes.push((
                    Some(*n),
                    format!("xc_definition value not a number: {line}"),
                )),
            },
        }
    }
    def
}

fn parse_species_pot(body: &[(usize, String)], notes: &mut Notes) -> Vec<SpeciesPot> {
    let mut out = Vec::new();
    for (n, line) in body {
        match line.split_once(char::is_whitespace) {
            Some((spec, pot)) => out.push(SpeciesPot {
                species: Some(spec.to_owned()),
                potential: potential_spec(pot.trim(), *n, notes),
            }),
            None => out.push(SpeciesPot {
                species: None,
                potential: potential_spec(line, *n, notes),
            }),
        }
    }
    out
}

fn potential_spec(pot: &str, line: usize, notes: &mut Notes) -> PotentialSpec {
    if pot.contains('|') {
        match parse_pspot(pot) {
            Some(p) => return PotentialSpec::PsPot(Box::new(p)),
            None => notes.push((Some(line), format!("could not parse PSPot string: {pot}"))),
        }
    }
    PotentialSpec::File(pot.to_owned())
}

/// Remove the first `open ... close` group from `s`, returning its comma (or
/// space) separated items. Outer `None` means an unterminated group.
fn take_group(s: &mut String, open: char, close: char) -> Option<Option<Vec<String>>> {
    let Some(start) = s.find(open) else {
        return Some(None);
    };
    let end = start + s.get(start..)?.find(close)?;
    let inner = s.get(start + open.len_utf8()..end)?;
    let items = inner
        .split(',')
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(str::to_owned)
        .collect();
    let rebuilt = format!("{}{}", s.get(..start)?, s.get(end + close.len_utf8()..)?);
    *s = rebuilt;
    Some(Some(items))
}

/// Consume a leading unsigned float (`2`, `2.1`, `.5`), returning it.
fn take_fp(s: &mut &str) -> Option<f64> {
    let end = s
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(s.len());
    let tok = s.get(..end)?;
    if !tok.bytes().any(|b| b.is_ascii_digit()) {
        return None;
    }
    let v = tok.parse::<f64>().ok()?;
    *s = s.get(end..)?;
    Some(v)
}

fn parse_projector(seg: &str) -> Option<Projector> {
    let mut chars = seg.chars();
    let kind = chars.next()?;
    let mut rest = chars.as_str();
    let beta_rc = take_fp(&mut rest);
    let mut beta_e = None;
    let mut e_src: Option<&str> = None;
    if let Some(r) = rest.strip_prefix('=') {
        e_src = Some(r.strip_prefix(['+', '-']).unwrap_or(r));
    } else if let Some(r) = rest.strip_prefix(['+', '-']) {
        e_src = Some(r);
    }
    if let Some(src) = e_src {
        let mut cursor = src;
        if let Some(v) = take_fp(&mut cursor) {
            beta_e = Some(v);
            rest = cursor;
        }
    }
    let mut beta_delta = None;
    if let Some(r) = rest.strip_prefix('@') {
        let mut cursor = r;
        beta_delta = take_fp(&mut cursor);
    }
    Some(Projector {
        r#type: kind.to_string(),
        beta_rc,
        beta_e,
        beta_delta,
    })
}

fn parse_beta_function(group: &str) -> Option<BetaFunction> {
    let mut chars = group.chars();
    let orbital = chars.next()?.to_digit(10)?;
    let shell_ind = chars.next()?.to_digit(10)? as usize;
    let shell = (*SHELLS.get(shell_ind)?).to_owned();
    let mut segments: Vec<String> = Vec::new();
    for c in chars.as_str().chars() {
        if PROJ_TYPES.contains(c) {
            segments.push(c.to_string());
        } else if let Some(seg) = segments.last_mut() {
            seg.push(c);
        }
    }
    let projectors = segments
        .iter()
        .map(|s| parse_projector(s))
        .collect::<Option<Vec<_>>>()?;
    Some(BetaFunction {
        orbital,
        shell,
        shell_ind,
        projectors,
    })
}

/// Parse a PSPot definition such as `-2|1.5|...` or `3|1.5|2.0|2.3|2.6|2.9|`.
fn parse_pspot(input: &str) -> Option<PsPotString> {
    let print = input.contains('[');
    let bar = input.find('|')?;
    let head = input.get(..bar)?;
    let poly_fit = head.contains('-');
    let mut s = match head.rfind('-') {
        Some(i) => format!("{}{}", head.get(..i)?, head.get(i + 1..)?),
        None => head.to_owned(),
    };
    s.push_str(input.get(bar..)?);
    let adjustment = take_group(&mut s, '{', '}')?;
    let testing = take_group(&mut s, '[', ']')?;
    let flags = take_group(&mut s, '(', ')')?;

    let first_bar = s.find('|')?;
    let first = s.get(..first_bar)?;
    let (local_energy, chan) = match first.split_once('=') {
        Some((e, c)) => (Some(num_f64(e.trim_start_matches('-'))?), c),
        None => (None, first),
    };
    let local_channel: u32 = chan.trim_matches('-').parse().ok()?;

    let mut fields: Vec<&str> = Vec::new();
    let mut remainder = s.get(first_bar + 1..)?;
    while let Some(i) = remainder.find('|') {
        fields.push(remainder.get(..i)?);
        remainder = remainder.get(i + 1..)?;
    }
    let (core, beta, coarse, medium, fine) = match fields.as_slice() {
        [c, co, me, fi] => (*c, None, *co, *me, *fi),
        [c, b, ri, co, me, fi] => (*c, Some((*b, *ri)), *co, *me, *fi),
        _ => return None,
    };
    let (beta_radius, r_inner) = match beta {
        Some((b, ri)) => (Some(num_f64(b)?), Some(num_f64(ri)?)),
        None => (None, None),
    };
    let beta_functions = if remainder.is_empty() {
        Vec::new()
    } else {
        remainder
            .split(':')
            .map(parse_beta_function)
            .collect::<Option<Vec<_>>>()?
    };

    Some(PsPotString {
        print,
        poly_fit,
        string: input.to_owned(),
        local_energy,
        local_channel,
        core_radius: num_f64(core)?,
        beta_radius,
        r_inner,
        coarse: num_f64(coarse)?,
        medium: num_f64(medium)?,
        fine: num_f64(fine)?,
        adjustment,
        testing,
        flags,
        beta_function_string: remainder.to_owned(),
        beta_functions,
    })
}

/// `Species value` line in a generic block.
fn spec_prop(line: &str) -> Option<(String, &str)> {
    let (spec, val) = line.split_once(char::is_whitespace)?;
    is_species(spec).then(|| (spec.to_owned(), val.trim()))
}

fn parse_general(body: &[(usize, String)]) -> GeneralBlock {
    let mut g = GeneralBlock::default();
    for (_, line) in body {
        if let Some((spec, val)) = spec_prop(line) {
            g.props.insert(spec, value_of(val));
            continue;
        }
        let toks: Vec<&str> = line.split_whitespace().collect();
        let nums: Option<Vec<f64>> = toks.iter().map(|t| num_f64(t)).collect();
        match nums {
            Some(row) if !row.is_empty() => g.data.push(row),
            _ => g.units = Some(line.clone()),
        }
    }
    g
}

/// `devel_code` holds `key=value` pairs, `NAME: ... :endNAME` sub-blocks and bare words.
fn parse_devel(body: &[(usize, String)]) -> BTreeMap<String, DevelEntry> {
    let main = body
        .iter()
        .map(|(_, l)| l.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let chars: Vec<char> = main.chars().collect();
    let at = |i: usize| chars.get(i).copied().unwrap_or('\0');

    let mut out: BTreeMap<String, DevelEntry> = BTreeMap::new();
    let mut sub_blocks: Vec<(String, String)> = Vec::new();
    let mut rest = String::new();
    let mut last = 0;
    let mut i = 0;
    while i < chars.len() {
        if is_ident(at(i)) && (i == 0 || !is_ident(at(i - 1))) {
            let mut j = i;
            while j < chars.len() && is_ident(at(j)) {
                j += 1;
            }
            if at(j) == ':' {
                let name: String = chars.get(i..j).unwrap_or(&[]).iter().collect();
                if let Some(close) = find_devel_end(&chars, j + 1, &name) {
                    let content: String = chars.get(j + 1..close).unwrap_or(&[]).iter().collect();
                    let block_end = close + ":end".len() + name.chars().count();
                    rest.extend(chars.get(last..i).unwrap_or(&[]));
                    sub_blocks.push((normalise_key(&name), content));
                    last = block_end;
                    i = block_end;
                    continue;
                }
            }
            i = j.max(i + 1);
            continue;
        }
        i += 1;
    }
    rest.extend(chars.get(last..).unwrap_or(&[]));

    for (title, content) in sub_blocks {
        let (pairs, words) = split_devel_tokens(&content);
        let mut block: BTreeMap<String, ParamValue> = pairs
            .into_iter()
            .map(|(k, v)| (normalise_key(&k), value_of(&v)))
            .collect();
        if !words.is_empty() {
            block.insert(
                "data".to_owned(),
                ParamValue::List(words.iter().map(|w| value_of(w)).collect()),
            );
        }
        match out.get_mut(&title) {
            Some(DevelEntry::Block(existing)) => existing.extend(block),
            _ => {
                out.insert(title, DevelEntry::Block(block));
            }
        }
    }

    let (pairs, words) = split_devel_tokens(&rest);
    for (k, v) in pairs {
        let key = normalise_key(&k);
        let key = if out.contains_key(&key) {
            format!("_{key}")
        } else {
            key
        };
        out.insert(key, DevelEntry::Value(value_of(&v)));
    }
    for w in words {
        if w.contains(['=', ':'])
            || w.is_empty()
            || !w
                .chars()
                .all(|c| c.is_ascii_alphabetic() || matches!(c, '_' | '-'))
        {
            continue;
        }
        let key = normalise_key(&w);
        if key.is_empty() {
            continue;
        }
        let key = if out.contains_key(&key) {
            format!("_{key}")
        } else {
            key
        };
        out.insert(key, DevelEntry::Absent);
    }
    out
}

/// Index of the `:` that starts `:endNAME` (case-insensitive) at or after `from`.
fn find_devel_end(chars: &[char], from: usize, name: &str) -> Option<usize> {
    let pattern: Vec<char> = format!(":end{name}").chars().collect();
    (from..chars.len()).find(|&k| {
        chars.get(k..k + pattern.len()).is_some_and(|w| {
            w.iter()
                .zip(&pattern)
                .all(|(a, b)| a.eq_ignore_ascii_case(b))
        })
    })
}

/// Split into `key=value` / `key:value` pairs and leftover words.
fn split_devel_tokens(s: &str) -> (Vec<(String, String)>, Vec<String>) {
    let mut pairs = Vec::new();
    let mut words = Vec::new();
    for tok in s.split_whitespace() {
        let split = tok.find(['=', ':']).and_then(|idx| {
            let k = tok.get(..idx)?;
            let v = tok.get(idx + 1..)?;
            (!k.is_empty() && k.chars().all(is_ident) && !v.is_empty())
                .then(|| (k.to_owned(), v.to_owned()))
        });
        match split {
            Some(pair) => pairs.push(pair),
            None => words.push(tok.to_owned()),
        }
    }
    (pairs, words)
}

/// Parse a `.cell` file.
pub fn parse_cell_reader<R: BufRead>(
    reader: R,
    options: &ParseOptions,
) -> Result<ParseOutput<CellData>, ParseError> {
    let mut r = LineReader::new(reader);
    let data = parse_document(&mut r, Kind::Cell)?;
    ParseOutput::finish(data, r.take_warnings(), options)
}

/// Parse a `.param` file.
pub fn parse_param_reader<R: BufRead>(
    reader: R,
    options: &ParseOptions,
) -> Result<ParseOutput<ParamData>, ParseError> {
    let mut r = LineReader::new(reader);
    let cell = parse_document(&mut r, Kind::Param)?;
    let data = ParamData {
        devel_code: cell.devel_code,
        params: cell.params,
    };
    ParseOutput::finish(data, r.take_warnings(), options)
}

super::text_entry_points!(
    parse_cell_reader,
    parse_cell_str,
    parse_cell_bytes,
    CellData
);
super::text_entry_points!(
    parse_param_reader,
    parse_param_str,
    parse_param_bytes,
    ParamData
);
