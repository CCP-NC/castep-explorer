//! Helpers for the "standard" `BEGIN header` blocks shared by `.bands`,
//! `.phonon`, `.phonon_dos`, `.efield` and `.tddft`.

use serde::{Deserialize, Serialize};

use crate::num::{parse_f64, parse_usize};
use crate::types::ThreeByThreeMatrix;

/// Fractional coordinates table as written in phonon-style headers
/// (struct-of-arrays, exactly as upstream's `HeaderAtomInfo`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct HeaderAtomInfo {
    pub index: Vec<usize>,
    pub spec: Vec<String>,
    pub u: Vec<f64>,
    pub v: Vec<f64>,
    pub w: Vec<f64>,
    pub mass: Vec<f64>,
}

impl HeaderAtomInfo {
    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    pub fn push(&mut self, row: FracCoordRow) {
        self.index.push(row.index);
        self.spec.push(row.spec);
        self.u.push(row.uvw[0]);
        self.v.push(row.uvw[1]);
        self.w.push(row.uvw[2]);
        self.mass.push(row.mass);
    }
}

/// One row of `<index> <u> <v> <w> <species> <mass>`.
#[derive(Debug, Clone, PartialEq)]
pub struct FracCoordRow {
    pub index: usize,
    pub uvw: [f64; 3],
    pub spec: String,
    pub mass: f64,
}

/// Parse `     2     0.250000    0.250000    0.250000   N:Tag    14.006740`.
pub fn parse_frac_coord_row(line: &str) -> Option<FracCoordRow> {
    let mut it = line.split_whitespace();
    let index = parse_usize(it.next()?)?;
    let u = parse_f64(it.next()?)?;
    let v = parse_f64(it.next()?)?;
    let w = parse_f64(it.next()?)?;
    let spec = it.next()?.to_owned();
    let mass = parse_f64(it.next()?)?;
    if it.next().is_some() {
        return None;
    }
    Some(FracCoordRow {
        index,
        uvw: [u, v, w],
        spec,
        mass,
    })
}

/// Parse `Number of ions         2` into `("ions", 2)`; multi-word keys such as
/// `Number of bins in DOS 2001` become `("bins in DOS", 2001)`. The value may be
/// written as a float (`2.0`) and is truncated like upstream's `int(float(val))`.
pub fn parse_number_of(line: &str) -> Option<(String, i64)> {
    let rest = line.trim_start().strip_prefix("Number of")?;
    let toks: Vec<&str> = rest.split_whitespace().collect();
    let (val, key) = toks.split_last()?;
    if key.is_empty() {
        return None;
    }
    let v = parse_f64(val)?;
    Some((key.join(" "), v as i64))
}

/// Read three whitespace-separated float rows into a matrix.
pub fn parse_matrix_rows(rows: [&str; 3]) -> Option<ThreeByThreeMatrix> {
    let mut m = [[0.0; 3]; 3];
    for (row, line) in m.iter_mut().zip(rows) {
        *row = crate::num::floats_n::<3>(line)?;
    }
    Some(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frac_rows() {
        let r = parse_frac_coord_row(
            "     2     0.250000    0.250000    0.250000   N:Tag    14.006740",
        )
        .unwrap();
        assert_eq!(r.index, 2);
        assert_eq!(r.spec, "N:Tag");
        assert_eq!(r.mass, 14.00674);
        assert!(parse_frac_coord_row("Fractional Co-ordinates").is_none());
        assert!(parse_frac_coord_row("1 0 0 0 B").is_none());
    }

    #[test]
    fn number_of() {
        assert_eq!(
            parse_number_of(" Number of ions         2"),
            Some(("ions".into(), 2))
        );
        assert_eq!(
            parse_number_of("Number of bins in DOS 2001"),
            Some(("bins in DOS".into(), 2001))
        );
        assert_eq!(parse_number_of("Number of"), None);
    }
}
