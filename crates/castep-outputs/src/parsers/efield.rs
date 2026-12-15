//! `.efield` files: electric-field response from a CASTEP run, with the
//! header, oscillator strengths and permittivity tables.

use std::io::BufRead;

use serde::{Deserialize, Serialize};

use crate::error::{ParseError, ParseOptions, ParseOutput};
use crate::num::{floats_n, parse_f64, parse_usize};
use crate::parsers::header::{parse_frac_coord_row, parse_number_of, HeaderAtomInfo};
use crate::reader::LineReader;
use crate::types::ThreeByThreeMatrix;

/// One table of Voigt-notation components, one entry per row of the file.
///
/// Oscillator-strength rows are `<mode index> <freq cm-1> <xx yy zz yz zx xy>`
/// and fill `n` and `freq`. Permittivity rows are `<freq cm-1> <xx yy zz yz zx xy>`
/// and leave `n` empty. The permittivity header also labels an `e_r` column, but
/// the data rows have no such column.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct EfieldTensor {
    /// Mode index of each oscillator (1-based). Empty for permittivity tables.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub n: Vec<usize>,
    /// Frequency in cm^-1.
    pub freq: Vec<f64>,
    /// `xx` Voigt component (oscillator strengths in (D/A)**2/amu, permittivity dimensionless).
    pub xx: Vec<f64>,
    /// `yy` Voigt component.
    pub yy: Vec<f64>,
    /// `zz` Voigt component.
    pub zz: Vec<f64>,
    /// `yz` Voigt component.
    pub yz: Vec<f64>,
    /// `zx` Voigt component.
    pub zx: Vec<f64>,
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
    /// Oscillator strength blocks in file order; components are in (D/A)**2/amu.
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

/// One parsed table row.
struct Row {
    n: Option<usize>,
    freq: f64,
    comps: [f64; 6],
}

impl EfieldTensor {
    fn push(&mut self, row: Row) {
        if let Some(n) = row.n {
            self.n.push(n);
        }
        let [xx, yy, zz, yz, zx, xy] = row.comps;
        self.freq.push(row.freq);
        self.xx.push(xx);
        self.yy.push(yy);
        self.zz.push(zz);
        self.yz.push(yz);
        self.zx.push(zx);
        self.xy.push(xy);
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

/// Oscillator: `<index> <freq> <6 components>`. Permittivity: `<freq> <6 components>`.
/// Extra trailing columns are ignored.
fn parse_row(text: &str, table: Table) -> Option<Row> {
    let mut it = text.split_whitespace();
    let n = match table {
        Table::Oscillator => Some(parse_usize(it.next()?)?),
        Table::Permittivity => None,
    };
    let freq = parse_f64(it.next()?)?;
    let comps: [f64; 6] = it
        .take(6)
        .map(parse_f64)
        .collect::<Option<Vec<f64>>>()?
        .try_into()
        .ok()?;
    Some(Row { n, freq, comps })
}

/// Read a `BEGIN ...` table block. Returns `None` when no row was parsed.
fn parse_table<R: BufRead>(
    r: &mut LineReader<R>,
    table: Table,
    end: &str,
) -> Result<Option<EfieldTensor>, ParseError> {
    let mut tensor = EfieldTensor::default();
    let mut ended = false;
    while let Some(line) = r.next_line()? {
        if line.contains(end) {
            ended = true;
            break;
        }
        if line.trim().is_empty() {
            continue;
        }
        match parse_row(line, table) {
            Some(row) => tensor.push(row),
            None => r.warn(format!("malformed row in {} block skipped", table.name())),
        }
    }
    if !ended {
        r.warn(format!(
            "truncated {} block: END marker not found",
            table.name()
        ));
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
