//! `.magres` files: NMR magnetic response tensors (shielding, electric field
//! gradients, J-coupling) with the calculation and atom metadata they belong to.

use std::collections::BTreeMap;
use std::io::BufRead;

use serde::{Deserialize, Serialize};

use crate::error::{Diagnostic, ParseError, ParseOptions, ParseOutput};
use crate::num::{is_overflow, parse_f64, parse_usize};
use crate::reader::LineReader;
use crate::types::{AtomEntry, AtomIndex, ThreeByThreeMatrix, ThreeVector};

/// A value attached to a pair of atoms, such as a J-coupling tensor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct AtomPairEntry<T> {
    /// First atom of the pair.
    pub atom_a: AtomIndex,
    /// Second atom of the pair.
    pub atom_b: AtomIndex,
    pub value: T,
}

/// The `[atoms]` block: cell, units and atomic positions.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct MagresAtoms {
    /// Units keyed by quantity (`lattice`, `atom`).
    pub units: BTreeMap<String, String>,
    /// Lattice vectors as nine row-major values in Angstrom.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lattice: Option<[f64; 9]>,
    /// Cartesian positions in Angstrom, in file order.
    pub coords: Vec<AtomEntry<ThreeVector>>,
}

/// The `[magres]` block: tensors per atom. Each value is the flattened tensor as
/// written in the file. The `*_efg`/`*_isc` raw keys are exposed under their
/// canonical names only.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct MagresTensors {
    /// Units keyed by raw quantity (`ms`, `efg`, `isc_fc`, ...).
    pub units: BTreeMap<String, String>,
    /// Magnetic resonance shielding tensor (`ms`), 9 values in ppm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub magnetic_resonance_shielding: Option<Vec<AtomEntry<Vec<f64>>>>,
    /// Electric field gradient tensor (`efg`), 9 values as written in the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub electric_field_gradient: Option<Vec<AtomEntry<Vec<f64>>>>,
    /// Local part of the electric field gradient (`efg_local`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_electric_field_gradient: Option<Vec<AtomEntry<Vec<f64>>>>,
    /// Non-local part of the electric field gradient (`efg_nonlocal`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonlocal_electric_field_gradient: Option<Vec<AtomEntry<Vec<f64>>>>,
    /// Fermi-contact J-coupling (`isc_fc`), 9 values as written in the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub j_coupling_fc: Option<Vec<AtomPairEntry<Vec<f64>>>>,
    /// Orbital J-coupling, `p` channel (`isc_orbital_p`), as written in the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub j_coupling_orbital_p: Option<Vec<AtomPairEntry<Vec<f64>>>>,
    /// Orbital J-coupling, `d` channel (`isc_orbital_d`), as written in the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub j_coupling_orbital_d: Option<Vec<AtomPairEntry<Vec<f64>>>>,
    /// Spin-dipolar J-coupling (`isc_spin`), as written in the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub j_coupling_spin: Option<Vec<AtomPairEntry<Vec<f64>>>>,
    /// Total J-coupling tensor (`isc`), as written in the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub j_coupling_k_total: Option<Vec<AtomPairEntry<Vec<f64>>>>,
}

/// Per-atom data from the legacy `[magres_old]` block.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct MagresAtomInfo {
    pub species: String,
    pub index: usize,
    /// Position from the `[atoms]` block in Angstrom.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coords: Option<ThreeVector>,
    /// Principal eigenvalues of the shielding tensor in ppm (`Eigenvalue` lines).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub eigvenvalue: Vec<f64>,
    /// Principal eigenvectors of the shielding tensor (`Eigenvector` lines).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub eigvenvector: Vec<ThreeVector>,
    /// Isotropic shielding in ppm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isotropic: Option<f64>,
    /// Anisotropy of the shielding tensor in ppm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anisotropy: Option<f64>,
    /// Asymmetry ratio of the shielding tensor (dimensionless).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asymmetry: Option<f64>,
    /// Any other `Label:` values of the block, keyed by normalised label.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, f64>,
}

/// Contents of a `.magres` file. Sections absent from the file are `None`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct MagresData {
    /// `[calculation]` block: run metadata keyed without the `calc_` prefix
    /// (for example `code_version`, `pspot`), values kept as text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calc: Option<BTreeMap<String, String>>,
    /// `[atoms]` block.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub atoms: Option<MagresAtoms>,
    /// `[magres]` block.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub magres: Option<MagresTensors>,
    /// Total shielding tensor from `[magres_old]` (ppm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_shielding: Option<ThreeByThreeMatrix>,
    /// Per-atom shielding details from `[magres_old]`, in atom order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub atom_info: Option<Vec<MagresAtomInfo>>,
}

/// One line of a block, with its 1-based line number for diagnostics.
pub(crate) struct Line {
    pub no: usize,
    pub text: String,
}

/// Read the lines of a block up to the closing line, which is consumed but not kept.
/// The flag is `false` if end of file came first (the block is truncated).
pub(crate) fn read_block<R: BufRead>(
    r: &mut LineReader<R>,
    is_end: impl Fn(&str) -> bool,
) -> Result<(Vec<Line>, bool), ParseError> {
    let mut lines = Vec::new();
    while let Some(text) = r.next_line()? {
        let closes = is_end(text);
        let owned = text.to_owned();
        if closes {
            return Ok((lines, true));
        }
        lines.push(Line {
            no: r.line_number(),
            text: owned,
        });
    }
    Ok((lines, false))
}

pub(crate) fn warn(diags: &mut Vec<Diagnostic>, line: usize, message: impl Into<String>) {
    diags.push(Diagnostic::warning(Some(line), message));
}

/// Port of `utility.normalise_key`: punctuation and spacing collapse to single
/// underscores, lower-cased, with no leading or trailing underscore.
pub(crate) fn normalise_key(s: &str) -> String {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("_")
        .to_lowercase()
}

/// Numeric tokens of a line (`get_numbers`). The flag reports a Fortran overflow
/// field that was skipped.
pub(crate) fn numbers(line: &str) -> (Vec<f64>, bool) {
    let mut overflow = false;
    let mut out = Vec::new();
    for tok in line.split_whitespace() {
        match parse_f64(tok) {
            Some(v) => out.push(v),
            None if is_overflow(tok) => overflow = true,
            None => {}
        }
    }
    (out, overflow)
}

fn is_word(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// `[name]` on a line of its own.
fn block_name(line: &str) -> Option<&str> {
    let inner = line.trim().strip_prefix('[')?.strip_suffix(']')?;
    is_word(inner).then_some(inner)
}

/// `[/name]` on a line of its own.
fn is_block_end(line: &str) -> bool {
    line.trim()
        .strip_prefix("[/")
        .and_then(|s| s.strip_suffix(']'))
        .is_some_and(is_word)
}

/// A line of `=` characters, which delimits per-atom sections in `[magres_old]`.
fn is_rule(line: &str) -> bool {
    !line.is_empty() && line.bytes().all(|b| b == b'=')
}

/// Upsert keyed by atom, keeping the first position as a Python dict would.
fn upsert<T>(list: &mut Vec<AtomEntry<T>>, atom: AtomIndex, value: T) {
    match list
        .iter_mut()
        .find(|e| e.species == atom.species && e.index == atom.index)
    {
        Some(e) => e.value = value,
        None => list.push(AtomEntry::new(atom, value)),
    }
}

fn upsert_pair<T>(
    list: &mut Vec<AtomPairEntry<T>>,
    atom_a: AtomIndex,
    atom_b: AtomIndex,
    value: T,
) {
    match list
        .iter_mut()
        .find(|e| e.atom_a == atom_a && e.atom_b == atom_b)
    {
        Some(e) => e.value = value,
        None => list.push(AtomPairEntry {
            atom_a,
            atom_b,
            value,
        }),
    }
}

/// Python's `determine_type(tok) is float`: the token starts like a float literal
/// (a decimal point or an exponent), which is how a Fortran-munged index looks.
fn looks_float(tok: &str) -> bool {
    let t = tok.strip_prefix(['+', '-']).unwrap_or(tok);
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    let rest = t.get(digits..).unwrap_or("").as_bytes();
    match rest {
        [b'.', next, ..] => digits > 0 || next.is_ascii_digit(),
        [b'.'] => digits > 0,
        [b'e' | b'E', tail @ ..] => {
            digits > 0
                && match tail {
                    [b'+' | b'-', d, ..] | [d, ..] => d.is_ascii_digit(),
                    _ => false,
                }
        }
        _ => false,
    }
}

/// Split a species label that Fortran has run into its index, `H11111` with a
/// 5-character index gives `("H", "11111")`.
fn split_munged(spec: &str, width: usize) -> (String, String) {
    let cut = spec.chars().count().saturating_sub(width);
    (
        spec.chars().take(cut).collect(),
        spec.chars().skip(cut).collect(),
    )
}

fn parse_values<S: AsRef<str>>(toks: &[S]) -> Option<Vec<f64>> {
    toks.iter().map(|t| parse_f64(t.as_ref())).collect()
}

fn process_calculation(lines: &[Line]) -> (BTreeMap<String, String>, Option<u32>) {
    let mut calc = BTreeMap::new();
    for line in lines {
        let Some((key, val)) = line.text.trim().split_once(char::is_whitespace) else {
            continue;
        };
        let name: String = key.chars().skip(5).collect();
        calc.insert(name, val.trim_start().to_owned());
    }
    let version = calc
        .get("code_version")
        .and_then(|v| v.split('.').next())
        .and_then(|major| major.trim().parse::<u32>().ok());
    (calc, version)
}

fn process_atoms(lines: &[Line], diags: &mut Vec<Diagnostic>) -> MagresAtoms {
    let mut atoms = MagresAtoms::default();
    for line in lines {
        let toks: Vec<&str> = line.text.split_whitespace().collect();
        match toks.as_slice() {
            ["lattice", vals @ ..] => {
                let lattice: Option<[f64; 9]> = parse_values(vals).and_then(|v| v.try_into().ok());
                match lattice {
                    Some(l) => atoms.lattice = Some(l),
                    None => warn(diags, line.no, "lattice needs nine numbers"),
                }
            }
            ["atom", _, spec, ind, pos @ ..] => {
                let pos: Option<ThreeVector> = parse_values(pos).and_then(|v| v.try_into().ok());
                match (parse_usize(ind), pos) {
                    (Some(index), Some(xyz)) => {
                        upsert(&mut atoms.coords, AtomIndex::new(*spec, index), xyz)
                    }
                    _ => warn(diags, line.no, "malformed atom line"),
                }
            }
            ["units", key, val] => {
                atoms.units.insert((*key).to_owned(), (*val).to_owned());
            }
            ["units", ..] => warn(diags, line.no, "malformed units line"),
            _ => {}
        }
    }
    atoms
}

fn process_magres(lines: &[Line], munge: usize, diags: &mut Vec<Diagnostic>) -> MagresTensors {
    let mut m = MagresTensors::default();
    for line in lines {
        let toks: Vec<&str> = line.text.split_whitespace().collect();
        let Some(&key) = toks.first() else { continue };
        match key {
            "units" => match toks.as_slice() {
                ["units", k, v] => {
                    m.units.insert((*k).to_owned(), (*v).to_owned());
                }
                _ => warn(diags, line.no, "malformed units line"),
            },
            "ms" | "efg" | "efg_local" | "efg_nonlocal" => {
                let [_, spec, ind, rest @ ..] = toks.as_slice() else {
                    warn(diags, line.no, "too few fields in tensor line");
                    continue;
                };
                let (species, index, values): (String, String, Vec<String>) = if looks_float(ind) {
                    let (head, tail) = split_munged(spec, munge);
                    let mut vals = vec![(*ind).to_owned()];
                    vals.extend(rest.iter().map(|s| (*s).to_owned()));
                    (head, tail, vals)
                } else {
                    (
                        (*spec).to_owned(),
                        (*ind).to_owned(),
                        rest.iter().map(|s| (*s).to_owned()).collect(),
                    )
                };
                let (Some(index), Some(values)) = (parse_usize(&index), parse_values(&values))
                else {
                    warn(diags, line.no, "malformed tensor line");
                    continue;
                };
                let slot = match key {
                    "ms" => &mut m.magnetic_resonance_shielding,
                    "efg" => &mut m.electric_field_gradient,
                    "efg_local" => &mut m.local_electric_field_gradient,
                    _ => &mut m.nonlocal_electric_field_gradient,
                };
                upsert(
                    slot.get_or_insert_with(Vec::new),
                    AtomIndex::new(species, index),
                    values,
                );
            }
            k if k.starts_with("isc") => {
                let slot = match k {
                    "isc_fc" => &mut m.j_coupling_fc,
                    "isc_orbital_p" => &mut m.j_coupling_orbital_p,
                    "isc_orbital_d" => &mut m.j_coupling_orbital_d,
                    "isc_spin" => &mut m.j_coupling_spin,
                    "isc" => &mut m.j_coupling_k_total,
                    _ => {
                        diags.push(Diagnostic::info(
                            Some(line.no),
                            format!("unrecognised J-coupling key '{k}' ignored"),
                        ));
                        continue;
                    }
                };
                let [_, spec_a, ind_a, spec_b, ind_b, rest @ ..] = toks.as_slice() else {
                    warn(diags, line.no, "too few fields in J-coupling line");
                    continue;
                };
                let (Some(ia), Some(ib), Some(values)) =
                    (parse_usize(ind_a), parse_usize(ind_b), parse_values(rest))
                else {
                    warn(diags, line.no, "malformed J-coupling line");
                    continue;
                };
                upsert_pair(
                    slot.get_or_insert_with(Vec::new),
                    AtomIndex::new(*spec_a, ia),
                    AtomIndex::new(*spec_b, ib),
                    values,
                );
            }
            _ => {}
        }
    }
    m
}

fn atom_entry<'a>(
    info: &'a mut Vec<MagresAtomInfo>,
    species: &str,
    index: usize,
) -> Option<&'a mut MagresAtomInfo> {
    let pos = match info
        .iter()
        .position(|a| a.species == species && a.index == index)
    {
        Some(p) => p,
        None => {
            info.push(MagresAtomInfo {
                species: species.to_owned(),
                index,
                ..Default::default()
            });
            info.len().saturating_sub(1)
        }
    };
    info.get_mut(pos)
}

fn process_magres_old(
    lines: &[Line],
    coords: &[AtomEntry<ThreeVector>],
    diags: &mut Vec<Diagnostic>,
) -> (Option<ThreeByThreeMatrix>, Vec<MagresAtomInfo>) {
    let mut info: Vec<MagresAtomInfo> = coords
        .iter()
        .map(|c| MagresAtomInfo {
            species: c.species.clone(),
            index: c.index,
            coords: Some(c.value),
            ..Default::default()
        })
        .collect();
    let mut total = None;
    let mut i = 0;
    while let Some(line) = lines.get(i) {
        i += 1;
        let text = line.text.as_str();
        if text.contains("TOTAL Shielding Tensor") {
            let mut rows: Vec<Vec<f64>> = Vec::new();
            let mut blanks = 0;
            while let Some(sub) = lines.get(i) {
                i += 1;
                if sub.text.trim().is_empty() {
                    blanks += 1;
                    if blanks == 2 {
                        break;
                    }
                    continue;
                }
                let (nums, overflow) = numbers(&sub.text);
                if overflow {
                    warn(diags, sub.no, "overflow in TOTAL Shielding Tensor");
                }
                if !nums.is_empty() {
                    rows.push(nums);
                }
            }
            if blanks < 2 {
                warn(diags, line.no, "truncated TOTAL Shielding Tensor");
            }
            let matrix: Option<ThreeByThreeMatrix> = rows
                .iter()
                .map(|r| <[f64; 3]>::try_from(r.as_slice()).ok())
                .collect::<Option<Vec<_>>>()
                .and_then(|v| v.try_into().ok());
            if matrix.is_none() {
                warn(diags, line.no, "TOTAL Shielding Tensor is not 3x3");
            }
            total = matrix;
        } else if is_rule(text) {
            let mut closed = false;
            while let Some(sub) = lines.get(i) {
                i += 1;
                if is_rule(&sub.text) {
                    closed = true;
                    break;
                }
            }
            if !closed {
                warn(diags, line.no, "truncated '=' section in [magres_old]");
            }
        } else if text.trim().is_empty() || text.contains('[') {
            continue;
        } else {
            let toks: Vec<&str> = text.split_whitespace().collect();
            let [spec, ind, key, vals @ ..] = toks.as_slice() else {
                warn(diags, line.no, "malformed [magres_old] line");
                continue;
            };
            let Some(index) = parse_usize(ind) else {
                warn(diags, line.no, "malformed atom index in [magres_old]");
                continue;
            };
            let Some(entry) = atom_entry(&mut info, spec, index) else {
                continue;
            };
            match *key {
                "Eigenvalue" => match vals.get(1).and_then(|t| parse_f64(t)) {
                    Some(v) => entry.eigvenvalue.push(v),
                    None => warn(diags, line.no, "malformed Eigenvalue line"),
                },
                "Eigenvector" => {
                    let xyz: Option<ThreeVector> = vals
                        .get(1..)
                        .and_then(parse_values)
                        .and_then(|v| v.try_into().ok());
                    match xyz {
                        Some(v) => entry.eigvenvector.push(v),
                        None => warn(diags, line.no, "malformed Eigenvector line"),
                    }
                }
                k if k.contains(':') => {
                    let name = normalise_key(k);
                    match vals.first().and_then(|t| parse_f64(t)) {
                        Some(v) => match name.as_str() {
                            "isotropic" => entry.isotropic = Some(v),
                            "anisotropy" => entry.anisotropy = Some(v),
                            "asymmetry" => entry.asymmetry = Some(v),
                            _ => {
                                entry.extra.insert(name, v);
                            }
                        },
                        None => warn(diags, line.no, format!("malformed value for '{k}'")),
                    }
                }
                _ => {}
            }
        }
    }
    (total, info)
}

fn munge_width(version: Option<u32>, line: usize, diags: &mut Vec<Diagnostic>) -> usize {
    match version {
        Some(v) if v < 22 => 3,
        Some(_) => 5,
        None => {
            warn(
                diags,
                line,
                "CASTEP version unknown (no [calculation] code_version); assuming CASTEP >= 22 species labels",
            );
            5
        }
    }
}

pub fn parse_magres_reader<R: BufRead>(
    reader: R,
    options: &ParseOptions,
) -> Result<ParseOutput<MagresData>, ParseError> {
    let mut r = LineReader::new(reader);
    let mut data = MagresData::default();
    let mut diags = Vec::new();
    let mut version: Option<u32> = None;
    let mut found = false;

    while let Some(line) = r.next_line()? {
        let Some(name) = block_name(line).map(str::to_owned) else {
            continue;
        };
        let start = r.line_number();
        let (lines, closed) = read_block(&mut r, is_block_end)?;
        if !closed {
            warn(
                &mut diags,
                r.line_number(),
                format!("truncated [{name}] block: keeping the lines read"),
            );
        }
        match name.as_str() {
            "calculation" => {
                let (calc, v) = process_calculation(&lines);
                data.calc = Some(calc);
                version = v;
                found = true;
            }
            "atoms" => {
                data.atoms = Some(process_atoms(&lines, &mut diags));
                found = true;
            }
            "magres" => {
                let munge = munge_width(version, start, &mut diags);
                data.magres = Some(process_magres(&lines, munge, &mut diags));
                found = true;
            }
            "magres_old" => {
                if data.atoms.is_none() {
                    warn(
                        &mut diags,
                        start,
                        "[magres_old] without an [atoms] block: no atom coordinates",
                    );
                }
                let coords = data.atoms.as_ref().map_or(&[][..], |a| a.coords.as_slice());
                let (total, info) = process_magres_old(&lines, coords, &mut diags);
                data.total_shielding = total;
                data.atom_info = Some(info);
                found = true;
            }
            _ => {}
        }
    }

    if !found {
        return Err(r.syntax_error(
            "no [calculation], [atoms], [magres] or [magres_old] block found in .magres file",
        ));
    }
    let mut warnings = r.take_warnings();
    warnings.extend(diags);
    ParseOutput::finish(data, warnings, options)
}

super::text_entry_points!(
    parse_magres_reader,
    parse_magres_str,
    parse_magres_bytes,
    MagresData
);

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> ParseOutput<MagresData> {
        parse_magres_str(text, &ParseOptions::default()).unwrap()
    }

    #[test]
    fn munged_species_index_is_split() {
        let text = "[calculation]\ncalc_code_version 23.1\n[/calculation]\n[magres]\nms H11111 1.0 2.0 3.0 4.0 5.0 6.0 7.0 8.0 9.0\n[/magres]\n";
        let out = parse(text);
        let ms = out
            .data
            .magres
            .unwrap()
            .magnetic_resonance_shielding
            .unwrap();
        assert_eq!(ms[0].species, "H");
        assert_eq!(ms[0].index, 11111);
        assert_eq!(ms[0].value.len(), 9);
    }

    #[test]
    fn old_version_uses_three_char_split() {
        let text = "[calculation]\ncalc_code_version 21.1\n[/calculation]\n[magres]\nms H111 1.0 2.0 3.0 4.0 5.0 6.0 7.0 8.0 9.0\n[/magres]\n";
        let ms = parse(text)
            .data
            .magres
            .unwrap()
            .magnetic_resonance_shielding
            .unwrap();
        assert_eq!((ms[0].species.as_str(), ms[0].index), ("H", 111));
    }

    #[test]
    fn float_detection_matches_upstream() {
        assert!(looks_float("1.0"));
        assert!(looks_float("-1."));
        assert!(looks_float(".5"));
        assert!(looks_float("1e5"));
        assert!(!looks_float("11111"));
        assert!(!looks_float("."));
        assert!(!looks_float("1e"));
        assert!(!looks_float("H"));
    }

    #[test]
    fn overflow_field_warns_and_skips_row() {
        let text = "[calculation]\ncalc_code_version 23.1\n[/calculation]\n[magres]\nms H 1 ******** 2.0 3.0\n[/magres]\n";
        let out = parse_magres_str(text, &ParseOptions::default()).unwrap();
        assert!(out
            .data
            .magres
            .unwrap()
            .magnetic_resonance_shielding
            .is_none());
        assert_eq!(out.warnings.len(), 1);
    }

    #[test]
    fn truncated_block_keeps_partial_data() {
        let text = "[atoms]\nlattice 1 0 0 0 1 0 0 0 1\natom H H 1 0.0 0.0 0.0\n";
        let out = parse(text);
        assert_eq!(out.warnings.len(), 1);
        assert_eq!(out.data.atoms.unwrap().coords.len(), 1);
    }

    #[test]
    fn no_blocks_is_an_error() {
        assert!(parse_magres_str("#$magres-abinitio-v1.0\n", &ParseOptions::default()).is_err());
    }
}
