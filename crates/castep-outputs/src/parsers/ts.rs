//! `.ts` files: transition-state search output (reagent, product and test
//! structures with energies, lattice vectors, atomic positions and forces).

use std::collections::BTreeMap;
use std::io::BufRead;

use serde::{Deserialize, Serialize};

use crate::error::{ParseError, ParseOptions, ParseOutput};
use crate::num::{parse_f64, parse_usize};
use crate::reader::LineReader;
use crate::types::ThreeVector;

/// One atom of a TS structure block, with its tagged vectors.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct TsAtom {
    /// Chemical species label.
    pub species: String,
    /// 1-based index of the atom within its species.
    pub index: usize,
    /// Position in Bohr (tag `R`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<ThreeVector>,
    /// Force in atomic units (tag `F`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub force: Option<ThreeVector>,
    /// Any other tagged 3-vector, keyed by its canonical name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub other: BTreeMap<String, ThreeVector>,
}

/// Structure at one point of a transition-state search.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct TsStructure {
    /// Reaction coordinate of the structure (dimensionless, 0 for reagent, 1 for product).
    pub reaction_coordinate: f64,
    /// Total energy and enthalpy in Hartree, one pair per `E` line.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub energy: Vec<[f64; 2]>,
    /// Lattice vectors in Bohr, one row per `h` line (rows of the cell matrix).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lattice_vectors: Vec<ThreeVector>,
    /// Atoms of the structure, in order of first appearance.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub atoms: Vec<TsAtom>,
    /// Any other global tag, keyed by its canonical name, with every row kept.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub other: BTreeMap<String, Vec<Vec<f64>>>,
}

/// Contents of a `.ts` file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct TsData {
    /// Whether the calculation is a TSS confirmation run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirmation: Option<bool>,
    /// Reagent structures, in file order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reagent: Vec<TsStructure>,
    /// Product structures, in file order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub product: Vec<TsStructure>,
    /// Intermediate (test) structures, in file order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub test: Vec<TsStructure>,
}

#[derive(Clone, Copy)]
enum Kind {
    Reagent,
    Product,
    Test,
}

/// Canonical name of a tag, following upstream `TAG_ALIASES`.
fn canonical_tag(tag: &str) -> &str {
    match tag {
        "E" => "energy",
        "T" => "temperature",
        "P" => "pressure",
        "h" => "lattice_vectors",
        "hv" => "lattice_velocity",
        "S" => "stress",
        "R" => "position",
        "V" => "velocity",
        "F" => "force",
        other => other,
    }
}

/// `REA|PRO|TST <index> <reaction coordinate>` opening a structure block.
fn parse_block_header(line: &str) -> Option<(Kind, f64)> {
    let t = line.trim_start();
    let (kind, rest) = [
        ("REA", Kind::Reagent),
        ("PRO", Kind::Product),
        ("TST", Kind::Test),
    ]
    .into_iter()
    .find_map(|(tag, kind)| t.strip_prefix(tag).map(|rest| (kind, rest)))?;
    let mut it = rest.split_whitespace();
    parse_usize(it.next()?)?;
    let reaction_coordinate = parse_f64(it.next()?)?;
    Some((kind, reaction_coordinate))
}

/// Split `<payload> <-- <tag>` into the payload and the first word of the tag.
fn split_tag(line: &str) -> Option<(&str, &str)> {
    let (body, tag) = line.split_once("<--")?;
    Some((body, tag.split_whitespace().next()?))
}

/// `<species> <index> <x> <y> <z> <-- <tag>` for an atom-resolved vector.
fn parse_atom_tag(body: &str) -> Option<(String, usize, ThreeVector)> {
    let toks: Vec<&str> = body.split_whitespace().collect();
    let [spec, index, x, y, z] = toks.as_slice() else {
        return None;
    };
    if !spec.starts_with(|c: char| c.is_ascii_uppercase()) {
        return None;
    }
    Some((
        (*spec).to_owned(),
        parse_usize(index)?,
        [parse_f64(x)?, parse_f64(y)?, parse_f64(z)?],
    ))
}

fn set_atom_vector(atom: &mut TsAtom, tag: &str, value: ThreeVector) {
    match tag {
        "position" => atom.position = Some(value),
        "force" => atom.force = Some(value),
        other => {
            atom.other.insert(other.to_owned(), value);
        }
    }
}

/// Read the rows of one structure block, up to its terminating blank line.
fn parse_block<R: BufRead>(
    r: &mut LineReader<R>,
    reaction_coordinate: f64,
) -> Result<TsStructure, ParseError> {
    let mut s = TsStructure {
        reaction_coordinate,
        energy: Vec::new(),
        lattice_vectors: Vec::new(),
        atoms: Vec::new(),
        other: BTreeMap::new(),
    };
    while let Some(line) = r.next_line()? {
        if line.trim().is_empty() {
            break;
        }
        let Some((body, tag)) = split_tag(line) else {
            continue;
        };
        let tag = canonical_tag(tag).to_owned();
        if let Some((species, index, value)) = parse_atom_tag(body) {
            match s
                .atoms
                .iter_mut()
                .find(|a| a.species == species && a.index == index)
            {
                Some(atom) => set_atom_vector(atom, &tag, value),
                None => {
                    let mut atom = TsAtom {
                        species,
                        index,
                        position: None,
                        force: None,
                        other: BTreeMap::new(),
                    };
                    set_atom_vector(&mut atom, &tag, value);
                    s.atoms.push(atom);
                }
            }
            continue;
        }
        let nums: Vec<f64> = body.split_whitespace().filter_map(parse_f64).collect();
        match (tag.as_str(), nums.as_slice()) {
            ("energy", [a, b]) => s.energy.push([*a, *b]),
            ("lattice_vectors", [a, b, c]) => s.lattice_vectors.push([*a, *b, *c]),
            ("energy" | "lattice_vectors", _) => {
                r.warn(format!("wrong number of values for tag {tag}; row skipped"));
            }
            _ => s.other.entry(tag).or_default().push(nums),
        }
    }
    Ok(s)
}

pub fn parse_ts_reader<R: BufRead>(
    reader: R,
    options: &ParseOptions,
) -> Result<ParseOutput<TsData>, ParseError> {
    let mut r = LineReader::new(reader);
    let mut data = TsData::default();
    let mut found = false;

    while let Some(line) = r.next_line()? {
        if line.contains("TSConfirmation") {
            found = true;
            data.confirmation = Some(true);
        } else if line.contains("REA") || line.contains("PRO") || line.contains("TST") {
            found = true;
            let text = line.to_owned();
            let line_no = r.line_number();
            match parse_block_header(&text) {
                Some((kind, reaction_coordinate)) => {
                    let s = parse_block(&mut r, reaction_coordinate)?;
                    match kind {
                        Kind::Reagent => data.reagent.push(s),
                        Kind::Product => data.product.push(s),
                        Kind::Test => data.test.push(s),
                    }
                }
                None => {
                    r.warn_at(line_no, "malformed TS block header; block skipped");
                    while let Some(next) = r.next_line()? {
                        if next.trim().is_empty() {
                            break;
                        }
                    }
                }
            }
        }
    }

    if !found {
        return Err(r.eof_error("no TSConfirmation or REA/PRO/TST block found"));
    }
    ParseOutput::finish(data, r.take_warnings(), options)
}

super::text_entry_points!(parse_ts_reader, parse_ts_str, parse_ts_bytes, TsData);
