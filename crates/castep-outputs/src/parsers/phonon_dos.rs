//! `.phonon_dos` files: phonon header, `q`-point gradients and the phonon density of states.

use std::collections::BTreeMap;
use std::io::BufRead;

use serde::{Deserialize, Serialize};

use crate::error::{ParseError, ParseOptions, ParseOutput};
use crate::num::{floats_n, parse_f64, parse_i64};
use crate::parsers::header::{parse_frac_coord_row, parse_number_of, HeaderAtomInfo};
use crate::reader::LineReader;
use crate::types::{ThreeByThreeMatrix, ThreeVector};

/// Phonon gradient information at one `q`-point.
///
/// Each list has one entry per phonon branch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct GradientInfo {
    /// `q`-point weight.
    pub pth: Vec<f64>,
    /// `q`-point in fractional reciprocal coordinates.
    pub qpt: ThreeVector,
    /// Branch index.
    pub n: Vec<i64>,
    /// Frequency of each branch in cm^-1.
    pub f: Vec<f64>,
    /// Magnitude of the gradient of `f` with respect to `q`, in cm^-1 per unit `q`.
    pub grad_qf: Vec<f64>,
}

/// Phonon density of states block.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct DosInfo {
    /// Frequencies in cm^-1.
    pub freq: Vec<f64>,
    /// Total density of states at each frequency.
    pub g: Vec<f64>,
    /// Per-species contributions to the density of states, keyed by species label.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub species: BTreeMap<String, Vec<f64>>,
}

/// Contents of a `.phonon_dos` file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct PhononDosData {
    /// Number of ions in the system.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ions: Option<i64>,
    /// Number of species in the system.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub species: Option<i64>,
    /// Number of phonon branches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branches: Option<i64>,
    /// Number of frequency bins in the density of states.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bins_in_dos: Option<i64>,
    /// Unit cell vectors in Angstrom.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_cell: Option<ThreeByThreeMatrix>,
    /// Atoms of the cell with fractional coordinates and masses.
    #[serde(default, skip_serializing_if = "HeaderAtomInfo::is_empty")]
    pub coords: HeaderAtomInfo,
    /// Gradients for each `q`-point, in file order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gradients: Vec<GradientInfo>,
    /// Density of states blocks, in file order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dos: Vec<DosInfo>,
}

fn parse_header<R: BufRead>(
    r: &mut LineReader<R>,
    data: &mut PhononDosData,
) -> Result<(), ParseError> {
    while let Some(line) = r.next_line()? {
        if line.trim().starts_with("END header") {
            return Ok(());
        }
        if line.trim_start().starts_with("Number of") {
            match parse_number_of(line) {
                Some((key, v)) => match key.as_str() {
                    "ions" => data.ions = Some(v),
                    "species" => data.species = Some(v),
                    "branches" => data.branches = Some(v),
                    "bins in DOS" => data.bins_in_dos = Some(v),
                    _ => {}
                },
                None => r.warn("malformed 'Number of' line in header"),
            }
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

fn parse_gradients<R: BufRead>(
    r: &mut LineReader<R>,
    gradients: &mut Vec<GradientInfo>,
) -> Result<(), ParseError> {
    let mut current: Option<GradientInfo> = None;
    while let Some(line) = r.next_line()? {
        let t = line.trim();
        if t.starts_with("END GRADIENTS") {
            gradients.extend(current.take());
            return Ok(());
        }
        if let Some(rest) = t.strip_prefix("q-pt=") {
            gradients.extend(current.take());
            let toks: Vec<&str> = rest.split_whitespace().collect();
            let parsed = match toks.as_slice() {
                [_, q1, q2, q3, pth, ..] => parse_f64(q1)
                    .zip(parse_f64(q2))
                    .zip(parse_f64(q3))
                    .zip(parse_f64(pth))
                    .map(|(((a, b), c), p)| ([a, b, c], p)),
                _ => None,
            };
            match parsed {
                Some((qpt, pth)) => {
                    current = Some(GradientInfo {
                        pth: vec![pth],
                        qpt,
                        n: Vec::new(),
                        f: Vec::new(),
                        grad_qf: Vec::new(),
                    })
                }
                None => r.warn("malformed q-pt line in GRADIENTS block"),
            }
        } else if let Some(g) = current.as_mut() {
            let toks: Vec<&str> = t.split_whitespace().collect();
            let row = match toks.as_slice() {
                [n, f, grad, ..] => parse_i64(n)
                    .zip(parse_f64(f))
                    .zip(parse_f64(grad))
                    .map(|((n, f), grad)| (n, f, grad)),
                _ => None,
            };
            match row {
                Some((n, f, grad)) => {
                    g.n.push(n);
                    g.f.push(f);
                    g.grad_qf.push(grad);
                }
                None if !t.is_empty() => r.warn("malformed row in GRADIENTS block skipped"),
                None => {}
            }
        }
    }
    gradients.extend(current.take());
    r.warn("truncated GRADIENTS block: END GRADIENTS not found");
    Ok(())
}

fn parse_dos<R: BufRead>(
    r: &mut LineReader<R>,
    species: &[String],
    dos: &mut Vec<DosInfo>,
) -> Result<(), ParseError> {
    let mut info = DosInfo {
        freq: Vec::new(),
        g: Vec::new(),
        species: species.iter().map(|s| (s.clone(), Vec::new())).collect(),
    };
    let width = 2 + species.len();
    while let Some(line) = r.next_line()? {
        let t = line.trim();
        if t.starts_with("END DOS") {
            if !info.freq.is_empty() {
                dos.push(info);
            }
            return Ok(());
        }
        if t.is_empty() {
            continue;
        }
        let vals: Option<Vec<f64>> = t.split_whitespace().map(parse_f64).collect();
        match vals {
            Some(v) if v.len() == width => {
                let mut it = v.into_iter();
                info.freq.extend(it.next());
                info.g.extend(it.next());
                for (name, col) in species.iter().zip(it) {
                    if let Some(series) = info.species.get_mut(name) {
                        series.push(col);
                    }
                }
            }
            _ => r.warn("malformed row in DOS block skipped"),
        }
    }
    if !info.freq.is_empty() {
        dos.push(info);
    }
    r.warn("truncated DOS block: END DOS not found");
    Ok(())
}

pub fn parse_phonon_dos_reader<R: BufRead>(
    reader: R,
    options: &ParseOptions,
) -> Result<ParseOutput<PhononDosData>, ParseError> {
    let mut r = LineReader::new(reader);
    let mut data = PhononDosData::default();
    let mut found = false;

    while let Some(line) = r.next_line()? {
        let t = line.trim();
        if t.starts_with("BEGIN header") {
            found = true;
            parse_header(&mut r, &mut data)?;
        } else if t.starts_with("BEGIN GRADIENTS") {
            found = true;
            parse_gradients(&mut r, &mut data.gradients)?;
        } else if t.starts_with("BEGIN DOS") {
            found = true;
            let species: Vec<String> = t.split_whitespace().skip(5).map(str::to_owned).collect();
            parse_dos(&mut r, &species, &mut data.dos)?;
        }
    }

    if !found {
        return Err(r.eof_error("no 'BEGIN header', 'BEGIN GRADIENTS' or 'BEGIN DOS' block found"));
    }
    ParseOutput::finish(data, r.take_warnings(), options)
}

super::text_entry_points!(
    parse_phonon_dos_reader,
    parse_phonon_dos_str,
    parse_phonon_dos_bytes,
    PhononDosData
);
