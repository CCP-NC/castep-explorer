//! `.bands` files: eigenvalues per k-point, with up/down channels for spin-polarised runs.

use std::io::BufRead;

use serde::{Deserialize, Serialize};

use crate::error::{ParseError, ParseOptions, ParseOutput};
use crate::num::{floats_n, is_overflow, parse_f64, parse_usize};
use crate::parsers::header::parse_number_of;
use crate::reader::LineReader;
use crate::types::{ThreeByThreeMatrix, ThreeVector};

/// One k-point of a `.bands` file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct BandsQData {
    /// Fractional coordinates of the k-point.
    pub qpt: ThreeVector,
    /// Weight of the k-point.
    pub weight: f64,
    /// Eigenvalues in atomic units (Hartree) of an unpolarised calculation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub band: Option<Vec<f64>>,
    /// Spin-up eigenvalues in atomic units (Hartree); present for spin-polarised runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub band_up: Option<Vec<f64>>,
    /// Spin-down eigenvalues in atomic units (Hartree); present for spin-polarised runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub band_down: Option<Vec<f64>>,
    /// Whether the k-point carries separate up and down eigenvalues.
    pub spin_comp: bool,
}

/// Contents of a `.bands` file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct BandsData {
    /// Number of eigenvalues per k-point and spin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eigenvalues: Option<i64>,
    /// Number of electrons in the system.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub electrons: Option<i64>,
    /// Number of k-points listed in the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub k_points: Option<i64>,
    /// Number of spin components (1 unpolarised, 2 polarised).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spin_components: Option<i64>,
    /// Fermi energies in atomic units (Hartree), one per spin channel for polarised runs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fermi_energy: Vec<f64>,
    /// Unit cell vectors in Bohr.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_cell: Option<ThreeByThreeMatrix>,
    /// Eigenvalues for each k-point, in file order.
    pub bands: Vec<BandsQData>,
}

/// A k-point whose eigenvalues are still being read.
struct KPoint {
    qpt: ThreeVector,
    weight: f64,
    values: Vec<f64>,
    up: Option<Vec<f64>>,
}

impl KPoint {
    fn finish(self) -> BandsQData {
        match self.up {
            Some(up) => BandsQData {
                qpt: self.qpt,
                weight: self.weight,
                band: None,
                band_up: Some(up),
                band_down: Some(self.values),
                spin_comp: true,
            },
            None => BandsQData {
                qpt: self.qpt,
                weight: self.weight,
                band: Some(self.values),
                band_up: None,
                band_down: None,
                spin_comp: false,
            },
        }
    }
}

/// `K-point <idx> <qx> <qy> <qz> <weight>`
fn parse_kpoint_line(line: &str) -> Option<(ThreeVector, f64)> {
    let toks: Vec<&str> = line.split_whitespace().collect();
    if toks.len() != 6 {
        return None;
    }
    let qpt = [
        parse_f64(toks.get(2)?)?,
        parse_f64(toks.get(3)?)?,
        parse_f64(toks.get(4)?)?,
    ];
    Some((qpt, parse_f64(toks.get(5)?)?))
}

pub fn parse_bands_reader<R: BufRead>(
    reader: R,
    options: &ParseOptions,
) -> Result<ParseOutput<BandsData>, ParseError> {
    let mut r = LineReader::new(reader);
    let mut data = BandsData::default();
    let mut current: Option<KPoint> = None;

    while let Some(line) = r.next_line()? {
        if line.starts_with("K-point") {
            if let Some(kp) = current.take() {
                data.bands.push(kp.finish());
            }
            match parse_kpoint_line(line) {
                Some((qpt, weight)) => {
                    current = Some(KPoint {
                        qpt,
                        weight,
                        values: Vec::new(),
                        up: None,
                    })
                }
                None => r.warn("malformed K-point line"),
            }
        } else if line.starts_with("Spin component") {
            let spin = line.split_whitespace().nth(2).and_then(parse_usize);
            match (spin, current.as_mut()) {
                (Some(1), _) | (_, None) => {}
                (Some(_), Some(kp)) => {
                    if kp.up.is_none() {
                        kp.up = Some(std::mem::take(&mut kp.values));
                    }
                }
                (None, Some(_)) => r.warn("malformed Spin component line"),
            }
        } else if line.trim_start().starts_with("Number of") {
            match parse_number_of(line) {
                Some((key, v)) => match key.as_str() {
                    "k-points" => data.k_points = Some(v),
                    "spin components" => data.spin_components = Some(v),
                    "electrons" => data.electrons = Some(v),
                    "eigenvalues" => data.eigenvalues = Some(v),
                    _ => {}
                },
                None => r.warn("malformed 'Number of' line"),
            }
        } else if line.contains("Fermi energ") {
            let values: Vec<f64> = line.split_whitespace().filter_map(parse_f64).collect();
            if !values.is_empty() {
                data.fermi_energy = values;
            }
        } else if line.contains("Unit cell vectors") {
            let mut rows = [[0.0; 3]; 3];
            for row in &mut rows {
                let Some(next) = r.next_line()? else { break };
                match floats_n::<3>(next) {
                    Some(v) => *row = v,
                    None => {
                        r.warn("malformed unit cell row");
                        break;
                    }
                }
            }
            data.unit_cell = Some(rows);
        } else if let Some(kp) = current.as_mut() {
            let mut toks = line.split_whitespace();
            if let (Some(tok), None) = (toks.next(), toks.next()) {
                if is_overflow(tok) {
                    r.warn("overflow ('*') in eigenvalue");
                } else if tok.contains('.') {
                    if let Some(v) = parse_f64(tok) {
                        kp.values.push(v);
                    }
                }
            }
        }
    }
    if let Some(kp) = current.take() {
        data.bands.push(kp.finish());
    }

    if data.bands.is_empty() {
        return Err(r.eof_error("no K-point eigenvalue blocks found in .bands file"));
    }
    if let Some(expected) = data.k_points {
        let found = data.bands.len();
        if usize::try_from(expected).map_or(true, |e| found < e) {
            r.warn(format!(
                "expected {expected} k-points but found {found}: file may be truncated"
            ));
        }
    }
    ParseOutput::finish(data, r.take_warnings(), options)
}

super::text_entry_points!(
    parse_bands_reader,
    parse_bands_str,
    parse_bands_bytes,
    BandsData
);
