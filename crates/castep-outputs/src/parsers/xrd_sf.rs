//! `.xrd_sf` files: X-ray structure factors per reciprocal lattice vector, split
//! into their augmentation, core, soft and reconstructed contributions.

use std::collections::BTreeMap;
use std::io::BufRead;

use serde::{Deserialize, Serialize};

use crate::error::{ParseError, ParseOptions, ParseOutput};
use crate::num::{parse_f64, parse_i64};
use crate::reader::LineReader;
use crate::types::Complex;

/// Contents of a `.xrd_sf` file. Each list has one entry per reciprocal lattice vector.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct XrdSfData {
    /// Structure factor contribution from the all-electron valence augmentation charge.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub f_aug: Vec<Complex>,
    /// Independent atom model structure factor (Koelling-Harmon atomic densities).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub f_iam: Vec<Complex>,
    /// DFT structure factor with the all-electron augmentation charge.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub f_paw: Vec<Complex>,
    /// DFT structure factor with the pseudised (inaccurate) augmentation charge.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub f_pp: Vec<Complex>,
    /// Contribution to `f_paw` from the frozen core electrons.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub f_core: Vec<Complex>,
    /// Contribution to `f_paw` from the soft valence charge.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub f_soft: Vec<Complex>,
    /// Reciprocal lattice vector `(h, k, l)` of each row.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub qvec: Vec<[i64; 3]>,
    /// Any other `Re(...)`/`Im(...)` column pair, keyed by its lower-case name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub other: BTreeMap<String, Vec<Complex>>,
}

/// `Re(F_PAW)` or `Im(F_PAW)` -> (is_real, `f_paw`).
fn parse_column(tok: &str) -> Option<(bool, String)> {
    let (kind, rest) = tok.split_once('(')?;
    let name = rest.strip_suffix(')')?;
    let is_real = match kind.to_ascii_lowercase().as_str() {
        "re" => true,
        "im" => false,
        _ => return None,
    };
    Some((is_real, name.to_ascii_lowercase()))
}

/// Set one complex column series on the matching typed field, or in `other`.
fn store(data: &mut XrdSfData, name: String, series: Vec<Complex>) {
    match name.as_str() {
        "f_aug" => data.f_aug = series,
        "f_iam" => data.f_iam = series,
        "f_paw" => data.f_paw = series,
        "f_pp" => data.f_pp = series,
        "f_core" => data.f_core = series,
        "f_soft" => data.f_soft = series,
        _ => {
            data.other.insert(name, series);
        }
    }
}

pub fn parse_xrd_sf_reader<R: BufRead>(
    reader: R,
    options: &ParseOptions,
) -> Result<ParseOutput<XrdSfData>, ParseError> {
    let mut r = LineReader::new(reader);
    let header = match r.next_line()? {
        Some(h) => h.to_owned(),
        None => return Err(r.eof_error("empty .xrd_sf file: missing column header")),
    };

    let columns: Vec<(bool, String)> = header
        .split_whitespace()
        .skip(3)
        .map(parse_column)
        .collect::<Option<_>>()
        .ok_or_else(|| r.syntax_error("unrecognised column in .xrd_sf header"))?;
    let ncols = columns.len();

    let mut names: Vec<String> = Vec::new();
    for (_, name) in &columns {
        if !names.contains(name) {
            names.push(name.clone());
        }
    }
    let mut pairs: Vec<(String, usize, usize)> = Vec::new();
    for name in names {
        let re_col = columns.iter().position(|(re, n)| *re && *n == name);
        let im_col = columns.iter().position(|(re, n)| !*re && *n == name);
        match (re_col, im_col) {
            (Some(re), Some(im)) => pairs.push((name, re, im)),
            _ => r.warn(format!(
                "column {name} lacks a matching Re/Im partner; dropped"
            )),
        }
    }

    let mut qvecs: Vec<[i64; 3]> = Vec::new();
    let mut series: Vec<Vec<Complex>> = vec![Vec::new(); pairs.len()];
    while let Some(line) = r.next_line()? {
        if line.trim().is_empty() {
            continue;
        }
        let toks: Vec<&str> = line.split_whitespace().collect();
        let qvec: Option<[i64; 3]> = toks
            .iter()
            .take(3)
            .map(|t| parse_i64(t))
            .collect::<Option<Vec<i64>>>()
            .and_then(|v| v.try_into().ok());
        let vals: Option<Vec<f64>> = toks
            .iter()
            .skip(3)
            .take(ncols)
            .map(|t| parse_f64(t))
            .collect();
        match (qvec, vals) {
            (Some(q), Some(v)) if v.len() == ncols => {
                qvecs.push(q);
                for ((_, re, im), out) in pairs.iter().zip(series.iter_mut()) {
                    if let (Some(re), Some(im)) = (v.get(*re), v.get(*im)) {
                        out.push(Complex::new(*re, *im));
                    }
                }
            }
            _ => r.warn("malformed or overflow row in .xrd_sf skipped"),
        }
    }

    let mut data = XrdSfData {
        qvec: qvecs,
        ..Default::default()
    };
    for ((name, _, _), s) in pairs.into_iter().zip(series) {
        store(&mut data, name, s);
    }
    ParseOutput::finish(data, r.take_warnings(), options)
}

super::text_entry_points!(
    parse_xrd_sf_reader,
    parse_xrd_sf_str,
    parse_xrd_sf_bytes,
    XrdSfData
);
