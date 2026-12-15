//! `.efield` files: electric-field response from a CASTEP run, with the
//! header, oscillator strengths and permittivity tables.

use std::io::BufRead;

use serde::{Deserialize, Serialize};

use crate::error::{ParseError, ParseOptions, ParseOutput};
use crate::num::{floats_n, parse_f64, parse_i64};
use crate::parsers::header::{parse_frac_coord_row, parse_number_of, HeaderAtomInfo};
use crate::reader::LineReader;
use crate::types::ThreeByThreeMatrix;

/// One table of Voigt-notation components tabulated against a frequency column.
///
/// Column labels follow upstream `castep_outputs`. In the oscillator-strength
/// block, `freq` holds the mode index and `xx` holds the first numeric column
/// after it (the frequency in cm^-1 in the CASTEP output); see the crate notes.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct EfieldTensor {
    /// Frequency column: mode index for oscillator strengths, frequency in cm^-1 for permittivity.
    pub freq: Vec<f64>,
    /// `xx` Voigt component.
    pub xx: Vec<f64>,
    /// `yy` Voigt component.
    pub yy: Vec<f64>,
    /// `zz` Voigt component.
    pub zz: Vec<f64>,
    /// `yz` Voigt component.
    pub yz: Vec<f64>,
    /// `xz` Voigt component.
    pub xz: Vec<f64>,
    /// `xy` Voigt component.
    pub xy: Vec<f64>,
}

/// Contents of a `.efield` file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct EfieldData {
    /// Number of ions in the system.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ions: Option<i64>,
    /// Number of phonon branches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branches: Option<i64>,
    /// Number of frequencies in the response tables.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frequencies: Option<i64>,
    /// Oscillator Q values as written in the header (dimensionless).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub oscillator_q: Vec<f64>,
    /// Unit cell vectors in Angstrom.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_cell: Option<ThreeByThreeMatrix>,
    /// Atoms of the cell with fractional coordinates and masses.
    #[serde(default, skip_serializing_if = "HeaderAtomInfo::is_empty")]
    pub coords: HeaderAtomInfo,
    /// Oscillator strength blocks in file order; oscillator strengths are in (D/A)^2/amu.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub oscillator_strengths: Vec<EfieldTensor>,
    /// Permittivity blocks in file order (dimensionless).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub permittivity: Vec<EfieldTensor>,
}

#[derive(Clone, Copy)]
enum Table {
    Oscillator,
    Permittivity,
}

impl Table {
    fn name(self) -> &'static str {
        match self {
            Table::Oscillator => "Oscillator Strengths",
            Table::Permittivity => "permittivity",
        }
    }
}

fn parse_header<R: BufRead>(
    r: &mut LineReader<R>,
    data: &mut EfieldData,
) -> Result<(), ParseError> {
    while let Some(line) = r.next_line()? {
        if line.contains("END header") {
            return Ok(());
        }
        if line.trim().starts_with("Number of") {
            match parse_number_of(line) {
                Some((key, v)) => match key.as_str() {
                    "ions" => data.ions = Some(v),
                    "branches" => data.branches = Some(v),
                    "frequencies" => data.frequencies = Some(v),
                    _ => {}
                },
                None => r.warn("malformed 'Number of' line in header"),
            }
        } else if line.contains("Oscillator Q") {
            data.oscillator_q = line.split_whitespace().filter_map(parse_f64).collect();
        } else if line.contains("Unit cell vectors") {
            let mut rows = [[0.0; 3]; 3];
            for row in &mut rows {
                let Some(next) = r.next_line()? else { break };
                match floats_n::<3>(next) {
                    Some(v) => *row = v,
                    None => {
                        r.warn("malformed unit cell row in header");
                        break;
                    }
                }
            }
            data.unit_cell = Some(rows);
        } else if let Some(row) = parse_frac_coord_row(line) {
            data.coords.push(row);
        }
    }
    r.warn("truncated header block: END header not found");
    Ok(())
}

/// Parse one row: a frequency column followed by six components. Extra trailing
/// columns are ignored, as upstream does.
fn push_row(
    t: &mut EfieldTensor,
    r: &mut LineReader<impl BufRead>,
    line_no: usize,
    text: &str,
    table: Table,
) {
    if text.trim().is_empty() {
        return;
    }
    let mut it = text.split_whitespace();
    let freq = it.next().and_then(|tok| match table {
        Table::Oscillator => parse_i64(tok).map(|v| v as f64),
        Table::Permittivity => parse_f64(tok),
    });
    let vals: Option<[f64; 6]> = it
        .take(6)
        .map(parse_f64)
        .collect::<Option<Vec<f64>>>()
        .and_then(|v| v.try_into().ok());
    match (freq, vals) {
        (Some(freq), Some([xx, yy, zz, yz, xz, xy])) => {
            t.freq.push(freq);
            t.xx.push(xx);
            t.yy.push(yy);
            t.zz.push(zz);
            t.yz.push(yz);
            t.xz.push(xz);
            t.xy.push(xy);
        }
        _ => r.warn_at(
            line_no,
            format!("malformed row in {} block skipped", table.name()),
        ),
    }
}

/// Read a `BEGIN ...` table block. Returns `None` when no row was parsed.
fn parse_table<R: BufRead>(
    r: &mut LineReader<R>,
    table: Table,
    end: &str,
) -> Result<Option<EfieldTensor>, ParseError> {
    let mut tensor = EfieldTensor::default();
    let mut pending: Option<(usize, String)> = None;
    let mut ended = false;
    while let Some(line) = r.next_line()? {
        if line.contains(end) {
            ended = true;
            break;
        }
        let text = line.to_owned();
        let line_no = r.line_number();
        if let Some((n, prev)) = pending.replace((line_no, text)) {
            push_row(&mut tensor, r, n, &prev, table);
        }
    }
    if ended {
        // Upstream `remove_bounds(1, 2)` also drops the last body line before the
        // END marker. The last row is therefore discarded here too, for parity.
        pending = None;
    } else {
        r.warn(format!(
            "truncated {} block: END marker not found",
            table.name()
        ));
    }
    if let Some((n, prev)) = pending {
        push_row(&mut tensor, r, n, &prev, table);
    }
    Ok((!tensor.freq.is_empty()).then_some(tensor))
}

pub fn parse_efield_reader<R: BufRead>(
    reader: R,
    options: &ParseOptions,
) -> Result<ParseOutput<EfieldData>, ParseError> {
    let mut r = LineReader::new(reader);
    let mut data = EfieldData::default();
    let mut found = false;

    while let Some(line) = r.next_line()? {
        if line.contains("BEGIN header") {
            found = true;
            parse_header(&mut r, &mut data)?;
        } else if line.contains("BEGIN Oscillator Strengths") {
            found = true;
            if let Some(t) = parse_table(&mut r, Table::Oscillator, "END Oscillator Strengths")? {
                data.oscillator_strengths.push(t);
            }
        } else if line.contains("BEGIN permittivity") {
            found = true;
            if let Some(t) = parse_table(&mut r, Table::Permittivity, "END permittivity")? {
                data.permittivity.push(t);
            }
        }
    }

    if !found {
        return Err(
            r.eof_error("no 'BEGIN header', 'Oscillator Strengths' or 'permittivity' block found")
        );
    }
    ParseOutput::finish(data, r.take_warnings(), options)
}

super::text_entry_points!(
    parse_efield_reader,
    parse_efield_str,
    parse_efield_bytes,
    EfieldData
);
