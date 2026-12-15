//! `.elastic` files: elastic, compliance and piezoelectric tensors, internal-strain
//! coupling and the cell/atom header they were computed for.

use std::collections::BTreeMap;
use std::io::BufRead;

use serde::{Deserialize, Serialize};

use super::header::{parse_frac_coord_row, parse_number_of, HeaderAtomInfo};
use super::magres::{normalise_key, numbers, read_block, warn, Line};
use crate::error::{Diagnostic, ParseError, ParseOptions, ParseOutput};
use crate::num::{all_floats, parse_f64, parse_usize};
use crate::reader::LineReader;
use crate::types::{AtomEntry, ThreeByThreeMatrix};

/// A tensor block: `BEGIN <name> (<units>)` followed by rows of numbers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct ElasticTensor {
    /// Units from the parentheses on the `BEGIN` line (for example `GPa`), if given.
    pub units: Option<String>,
    /// Rows of the tensor as written in the file: six columns for elastic,
    /// compliance and piezoelectric tensors.
    pub val: Vec<Vec<f64>>,
}

/// The `Internal Strain` block: per-atom coupling of strain to atomic positions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct InternalStrain {
    /// Units from the parentheses on the `BEGIN` line (for example `eV/A`), if given.
    pub units: Option<String>,
    /// Per atom, in order of first appearance. Each entry holds one row per
    /// Cartesian direction (X, Y, Z): the atom index followed by six strain components.
    pub atoms: Vec<AtomEntry<Vec<Vec<f64>>>>,
}

/// Contents of a `.elastic` file. Blocks absent from the file are `None`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct ElasticData {
    /// Number of ions in the cell (`Number of ions` in the header).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ions: Option<i64>,
    /// Unit cell vectors as rows, in the units of the header (Angstrom).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_cell: Option<ThreeByThreeMatrix>,
    /// Fractional coordinates of the atoms from the header. Absent when the header
    /// lists none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coords: Option<HeaderAtomInfo>,
    /// `Elastic Constants` (clamped-ion stiffness, GPa).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elastic_constants: Option<ElasticTensor>,
    /// `Compliance Matrix` (GPa^-1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compliance_matrix: Option<ElasticTensor>,
    /// `Elastic Constants [Frozen Ion]` (GPa).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elastic_constants_frozen_ion: Option<ElasticTensor>,
    /// `Relaxed Ion Contribution` (GPa).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relaxed_ion_contribution: Option<ElasticTensor>,
    /// `Internal Strain` (eV/A).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub internal_strain: Option<InternalStrain>,
    /// `Piezoelectric` tensor (C/m^2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub piezoelectric: Option<ElasticTensor>,
    /// `Piezoelectric [Frozen Ion]` (C/m^2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub piezoelectric_frozen_ion: Option<ElasticTensor>,
    /// `Relaxed Ion Piezoelectric Contribution` (C/m^2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relaxed_ion_piezoelectric_contribution: Option<ElasticTensor>,
    /// Any other `BEGIN <name>` tensor block, keyed by normalised name.
    #[serde(flatten)]
    pub other: BTreeMap<String, ElasticTensor>,
}

/// `\s*BEGIN <key>(<units>)?` as matched by upstream's `ELASTIC_BLOCK_RE`.
fn parse_begin(line: &str) -> Option<(String, Option<String>)> {
    let rest = line.trim_start().strip_prefix("BEGIN ")?;
    let (key, after) = match rest.split_once('(') {
        Some((k, a)) => (k, Some(a)),
        None => (rest, None),
    };
    if key.is_empty() {
        return None;
    }
    let units = after
        .and_then(|a| a.split_once(')'))
        .map(|(u, _)| u)
        .filter(|u| !u.is_empty())
        .map(str::to_owned);
    Some((key.to_owned(), units))
}

fn tensor_rows(lines: &[Line], diags: &mut Vec<Diagnostic>) -> Vec<Vec<f64>> {
    let mut rows = Vec::new();
    for line in lines {
        let (nums, overflow) = numbers(&line.text);
        if overflow {
            warn(diags, line.no, "overflow ('*') in tensor row");
        }
        if !nums.is_empty() {
            rows.push(nums);
        }
    }
    rows
}

/// `<index> <spec> <X|Y|Z> <six strain components>`
fn internal_strain(
    lines: &[Line],
    units: Option<String>,
    diags: &mut Vec<Diagnostic>,
) -> InternalStrain {
    let mut atoms: Vec<AtomEntry<Vec<Vec<f64>>>> = Vec::new();
    for line in lines {
        let toks: Vec<&str> = line.text.split_whitespace().collect();
        if toks.is_empty() {
            continue;
        }
        let atom = match toks.as_slice() {
            [idx, spec, dir, rest @ ..] => {
                let dir_ok = matches!(*dir, "X" | "Y" | "Z");
                let vals_ok =
                    rest.len() >= 6 && rest.iter().take(6).all(|t| parse_f64(t).is_some());
                match (parse_usize(idx), dir_ok && vals_ok) {
                    (Some(index), true) => Some((index, (*spec).to_owned())),
                    _ => None,
                }
            }
            _ => None,
        };
        let Some((index, species)) = atom else {
            warn(diags, line.no, "malformed Internal Strain row");
            continue;
        };
        let (row, overflow) = numbers(&line.text);
        if overflow {
            warn(diags, line.no, "overflow ('*') in Internal Strain row");
        }
        match atoms
            .iter_mut()
            .find(|a| a.species == species && a.index == index)
        {
            Some(a) => a.value.push(row),
            None => atoms.push(AtomEntry {
                species,
                index,
                value: vec![row],
            }),
        }
    }
    InternalStrain { units, atoms }
}

/// Header block: `Number of ...`, `Unit cell vectors` and fractional coordinate rows.
fn process_header(
    lines: &[Line],
    diags: &mut Vec<Diagnostic>,
) -> (Option<i64>, Option<ThreeByThreeMatrix>, HeaderAtomInfo) {
    let mut ions = None;
    let mut cell = None;
    let mut coords = HeaderAtomInfo::default();
    let mut i = 0;
    while let Some(line) = lines.get(i) {
        i += 1;
        let text = line.text.as_str();
        if text.trim_start().starts_with("Number of") {
            match parse_number_of(text) {
                Some((key, v)) if key == "ions" => ions = Some(v),
                Some((key, _)) => diags.push(Diagnostic::info(
                    Some(line.no),
                    format!("header count '{key}' not recorded"),
                )),
                None => warn(diags, line.no, "malformed 'Number of' line"),
            }
        } else if text.contains("Unit cell vectors") {
            let rows: Vec<&Line> = lines.iter().skip(i).take(3).collect();
            i += rows.len();
            let matrix: Option<ThreeByThreeMatrix> = rows
                .iter()
                .map(|l| all_floats(&l.text).and_then(|v| <[f64; 3]>::try_from(v).ok()))
                .collect::<Option<Vec<_>>>()
                .and_then(|v| v.try_into().ok());
            match matrix {
                Some(m) => cell = Some(m),
                None => warn(diags, line.no, "malformed unit cell vectors"),
            }
        } else if let Some(row) = parse_frac_coord_row(text) {
            coords.push(row);
        }
    }
    (ions, cell, coords)
}

fn store(data: &mut ElasticData, key: String, tensor: ElasticTensor) {
    match key.as_str() {
        "elastic_constants" => data.elastic_constants = Some(tensor),
        "compliance_matrix" => data.compliance_matrix = Some(tensor),
        "elastic_constants_frozen_ion" => data.elastic_constants_frozen_ion = Some(tensor),
        "relaxed_ion_contribution" => data.relaxed_ion_contribution = Some(tensor),
        "piezoelectric" => data.piezoelectric = Some(tensor),
        "piezoelectric_frozen_ion" => data.piezoelectric_frozen_ion = Some(tensor),
        "relaxed_ion_piezoelectric_contribution" => {
            data.relaxed_ion_piezoelectric_contribution = Some(tensor)
        }
        _ => {
            data.other.insert(key, tensor);
        }
    }
}

pub fn parse_elastic_reader<R: BufRead>(
    reader: R,
    options: &ParseOptions,
) -> Result<ParseOutput<ElasticData>, ParseError> {
    let mut r = LineReader::new(reader);
    let mut data = ElasticData::default();
    let mut diags = Vec::new();
    let mut found = false;

    while let Some(line) = r.next_line()? {
        if line.contains("BEGIN header") {
            let start = r.line_number();
            let (lines, closed) = read_block(&mut r, |t| t.contains("END header"))?;
            if !closed {
                warn(
                    &mut diags,
                    start,
                    "truncated header block: keeping the lines read",
                );
            }
            let (ions, cell, coords) = process_header(&lines, &mut diags);
            data.ions = ions;
            data.unit_cell = cell;
            data.coords = (!coords.is_empty()).then_some(coords);
            found = true;
        } else if line.contains("BEGIN Internal Strain") {
            let first = line.to_owned();
            let start = r.line_number();
            let (lines, closed) = read_block(&mut r, |t| t.contains("END"))?;
            if !closed {
                warn(
                    &mut diags,
                    start,
                    "truncated Internal Strain block: keeping the lines read",
                );
            }
            let units = match parse_begin(&first) {
                Some((_, units)) => units,
                None => {
                    warn(&mut diags, start, "malformed BEGIN line");
                    None
                }
            };
            data.internal_strain = Some(internal_strain(&lines, units, &mut diags));
            found = true;
        } else if line.contains("BEGIN") {
            let first = line.to_owned();
            let start = r.line_number();
            let (lines, closed) = read_block(&mut r, |t| t.contains("END"))?;
            if !closed {
                warn(
                    &mut diags,
                    start,
                    "truncated tensor block: keeping the lines read",
                );
            }
            match parse_begin(&first) {
                Some((raw, units)) => {
                    let key = normalise_key(&raw);
                    let key = key
                        .strip_suffix("_xx_yy_zz_yz_zx_xy")
                        .unwrap_or(&key)
                        .to_owned();
                    let val = tensor_rows(&lines, &mut diags);
                    store(&mut data, key, ElasticTensor { units, val });
                    found = true;
                }
                None => warn(&mut diags, start, "malformed BEGIN line"),
            }
        }
    }

    if !found {
        return Err(r.syntax_error("no BEGIN blocks found in .elastic file"));
    }
    let mut warnings = r.take_warnings();
    warnings.extend(diags);
    ParseOutput::finish(data, warnings, options)
}

super::text_entry_points!(
    parse_elastic_reader,
    parse_elastic_str,
    parse_elastic_bytes,
    ElasticData
);

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> ParseOutput<ElasticData> {
        parse_elastic_str(text, &ParseOptions::default()).unwrap()
    }

    #[test]
    fn begin_line_keys_and_units() {
        assert_eq!(
            parse_begin("BEGIN Elastic Constants  (GPa)"),
            Some(("Elastic Constants  ".into(), Some("GPa".into())))
        );
        assert_eq!(
            parse_begin("BEGIN Piezoelectric"),
            Some(("Piezoelectric".into(), None))
        );
        assert_eq!(parse_begin("BEGIN (GPa)"), None);
    }

    #[test]
    fn unknown_block_goes_to_other() {
        let out = parse("BEGIN Foo Bar (au)\n 1.0 2.0\nEND Foo Bar\n");
        let other = out.data.other.get("foo_bar").unwrap();
        assert_eq!(other.units.as_deref(), Some("au"));
        assert_eq!(other.val, vec![vec![1.0, 2.0]]);
    }

    #[test]
    fn overflow_row_warns() {
        let out = parse("BEGIN Piezoelectric (C/m^2)\n ******** 2.0\nEND Piezoelectric\n");
        assert_eq!(out.warnings.len(), 1);
        assert_eq!(out.data.piezoelectric.unwrap().val, vec![vec![2.0]]);
    }

    #[test]
    fn truncated_block_keeps_partial_rows() {
        let out = parse("BEGIN Compliance Matrix (GPa^-1)\n 1.0 2.0\n");
        assert_eq!(out.warnings.len(), 1);
        assert_eq!(out.data.compliance_matrix.unwrap().val.len(), 1);
    }

    #[test]
    fn header_counts_and_cell() {
        let text = "BEGIN header\n Number of ions 2\n Unit cell vectors (A)\n 1 0 0\n 0 1 0\n 0 0 1\n END header\n";
        let out = parse(text);
        assert_eq!(out.data.ions, Some(2));
        assert_eq!(
            out.data.unit_cell,
            Some([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]])
        );
        assert!(out.data.coords.is_none());
        assert!(out.warnings.is_empty());
    }

    #[test]
    fn internal_strain_groups_rows_by_atom() {
        let text = "BEGIN Internal Strain (eV/A)\n 1 Al X 1 2 3 4 5 6\n 1 Al Y 1 2 3 4 5 6\nEND Internal Strain\n";
        let out = parse(text);
        let strain = out.data.internal_strain.unwrap();
        assert_eq!(strain.units.as_deref(), Some("eV/A"));
        assert_eq!(strain.atoms.len(), 1);
        assert_eq!(strain.atoms[0].value.len(), 2);
        assert_eq!(strain.atoms[0].value[0].len(), 7);
    }

    #[test]
    fn no_blocks_is_an_error() {
        assert!(parse_elastic_str("just text\n", &ParseOptions::default()).is_err());
    }
}
