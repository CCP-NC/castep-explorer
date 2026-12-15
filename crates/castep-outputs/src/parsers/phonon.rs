//! `.phonon` files: a header followed by one block per q-point holding the
//! mode frequencies (and optional IR / Raman intensities) and the eigenvectors.

use std::io::BufRead;

use serde::{Deserialize, Serialize};

use super::header::{parse_frac_coord_row, parse_number_of, HeaderAtomInfo};
use crate::error::{ParseError, ParseOptions, ParseOutput};
use crate::num::{all_floats, parse_f64};
use crate::reader::LineReader;
use crate::types::{Complex, ComplexThreeVector, ThreeByThreeMatrix, ThreeVector};

/// One q-point of a `.phonon` file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct PhononFileQPoint {
    /// Q-point in 1/Å.
    pub qpt: ThreeVector,
    /// Weight of the q-point.
    pub weight: f64,
    /// Direction to the next q-point, present only when the q-point line carries it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<ThreeVector>,
    /// Mode frequencies in cm⁻¹, one per branch.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub eigenvalues: Vec<f64>,
    /// IR intensities in (D/Å)²/amu. Only the modes whose column is filled are listed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ir_intensity: Vec<f64>,
    /// Raman activities in Å⁴/amu. Only the modes whose column is filled are listed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub raman_intensity: Vec<f64>,
    /// Eigenvectors in file order (one per branch and ion). Each holds the complex
    /// X, Y and Z components of the displacement of that ion in that mode.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub eigenvectors: Vec<ComplexThreeVector>,
}

/// Contents of a `.phonon` file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct PhononData {
    /// Unit cell vectors in Å, one per row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_cell: Option<ThreeByThreeMatrix>,
    /// Atoms of the cell: fractional coordinates (`u`, `v`, `w`) and species masses.
    pub coords: HeaderAtomInfo,
    /// Number of ions in the cell.
    pub ions: usize,
    /// Number of phonon branches (`3 * ions`).
    pub branches: usize,
    /// Number of q-point wavevectors in the calculation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wavevectors: Option<usize>,
    /// Q-points in file order. Q-points whose block is malformed or truncated are dropped.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub qpts: Vec<PhononFileQPoint>,
}

/// Header values; a later `BEGIN header` block overwrites the keys it contains.
#[derive(Debug, Default)]
struct Header {
    ions: Option<usize>,
    branches: Option<usize>,
    wavevectors: Option<usize>,
    unit_cell: Option<ThreeByThreeMatrix>,
    coords: HeaderAtomInfo,
}

/// What a line of the file starts.
enum Block {
    Header,
    /// Holds the q-point line.
    QPoint(String),
    Eigenvectors,
}

enum QPointRead {
    Complete(PhononFileQPoint),
    /// A numeric field was unusable; a warning has been recorded.
    Discarded,
    Truncated,
}

enum EigenvectorRead {
    Complete(Vec<ComplexThreeVector>),
    /// A numeric field was unusable; a warning has been recorded.
    Discarded,
    Truncated,
}

pub fn parse_phonon_reader<R: BufRead>(
    reader: R,
    options: &ParseOptions,
) -> Result<ParseOutput<PhononData>, ParseError> {
    let mut r = LineReader::new(reader);
    let mut header = Header::default();
    let mut qpts = Vec::new();
    let mut pending: Option<PhononFileQPoint> = None;
    let mut skip_eigenvectors = false;

    loop {
        let block = match r.next_line()? {
            None => break,
            Some(line) => {
                if line.contains("BEGIN header") {
                    Block::Header
                } else if line.contains("q-pt") {
                    Block::QPoint(line.to_owned())
                } else if line.contains("Mode Ion") {
                    Block::Eigenvectors
                } else {
                    continue;
                }
            }
        };
        match block {
            Block::Header => read_header(&mut r, &mut header)?,
            Block::QPoint(text) => {
                if pending.take().is_some() {
                    r.warn("q-point has no eigenvector block; previous q-point dropped");
                }
                skip_eigenvectors = false;
                let (_, branches) = counts(&r, &header)?;
                match read_qpoint(&mut r, &text, branches)? {
                    QPointRead::Complete(qp) => pending = Some(qp),
                    QPointRead::Discarded => skip_eigenvectors = true,
                    QPointRead::Truncated => {}
                }
            }
            Block::Eigenvectors => {
                let (ions, branches) = counts(&r, &header)?;
                let expected = branches
                    .checked_mul(ions)
                    .ok_or_else(|| r.syntax_error("ion and branch counts overflow"))?;
                let end_marker = format!("{branches:>4}{ions:>4}");
                let skipped = std::mem::take(&mut skip_eigenvectors);
                match read_eigenvectors(&mut r, &end_marker, expected)? {
                    EigenvectorRead::Complete(eigenvectors) => match pending.take() {
                        Some(mut qp) => {
                            qp.eigenvectors = eigenvectors;
                            qpts.push(qp);
                        }
                        None if !skipped => {
                            r.warn("eigenvector block without a preceding q-point block; skipped")
                        }
                        None => {}
                    },
                    EigenvectorRead::Discarded | EigenvectorRead::Truncated => pending = None,
                }
            }
        }
    }

    if pending.is_some() {
        r.warn("truncated file: last q-point has no eigenvector block");
    }
    let (ions, branches) = counts(&r, &header)?;
    let data = PhononData {
        unit_cell: header.unit_cell,
        coords: header.coords,
        ions,
        branches,
        wavevectors: header.wavevectors,
        qpts,
    };
    ParseOutput::finish(data, r.take_warnings(), options)
}

super::text_entry_points!(
    parse_phonon_reader,
    parse_phonon_str,
    parse_phonon_bytes,
    PhononData
);

/// `(ions, branches)` from the header, or a syntax error if either is missing.
fn counts<R: BufRead>(r: &LineReader<R>, header: &Header) -> Result<(usize, usize), ParseError> {
    match (header.ions, header.branches) {
        (Some(ions), Some(branches)) => Ok((ions, branches)),
        _ => Err(r.syntax_error("missing 'Number of ions' or 'Number of branches' in header")),
    }
}

/// Read the lines of a `BEGIN header` block up to `END header`.
fn read_header<R: BufRead>(r: &mut LineReader<R>, header: &mut Header) -> Result<(), ParseError> {
    header.coords = HeaderAtomInfo::default();
    loop {
        let Some(line) = r.next_line()? else {
            r.warn("truncated file: header has no 'END header' line");
            return Ok(());
        };
        if line.contains("END header") {
            return Ok(());
        }
        if line.trim_start().starts_with("Number of") {
            match parse_number_of(line) {
                Some((key, value)) => {
                    let value = usize::try_from(value).ok();
                    match (key.as_str(), value) {
                        ("ions", Some(v)) => header.ions = Some(v),
                        ("branches", Some(v)) => header.branches = Some(v),
                        ("wavevectors", Some(v)) => header.wavevectors = Some(v),
                        _ => {
                            let msg = format!("ignored unknown header entry '{}'", line.trim());
                            r.info(msg);
                        }
                    }
                }
                None => {
                    let msg = format!("malformed header entry '{}'", line.trim());
                    r.warn(msg);
                }
            }
        } else if line.contains("Unit cell vectors") {
            if let Some(cell) = read_unit_cell(r)? {
                header.unit_cell = Some(cell);
            }
        } else if let Some(row) = parse_frac_coord_row(line) {
            header.coords.push(row);
        }
    }
}

/// Read the three rows following a `Unit cell vectors` line.
fn read_unit_cell<R: BufRead>(
    r: &mut LineReader<R>,
) -> Result<Option<ThreeByThreeMatrix>, ParseError> {
    let mut cell = [[0.0; 3]; 3];
    for row in &mut cell {
        let Some(line) = r.next_line()? else {
            r.warn("truncated file: unit cell vectors incomplete");
            return Ok(None);
        };
        let Some(vals) = all_floats(line).and_then(|v| ThreeVector::try_from(v).ok()) else {
            r.warn("malformed unit cell vector");
            return Ok(None);
        };
        *row = vals;
    }
    Ok(Some(cell))
}

/// Read a q-point block: the q-point line (already in `text`), the frequency rows and
/// the `Phonon Eigenvectors` line that closes it.
fn read_qpoint<R: BufRead>(
    r: &mut LineReader<R>,
    text: &str,
    branches: usize,
) -> Result<QPointRead, ParseError> {
    let toks: Vec<&str> = text.split_whitespace().collect();
    let [_, _, x, y, z, w, dir @ ..] = toks.as_slice() else {
        return Err(r.syntax_error(format!("malformed q-point line '{}'", text.trim())));
    };
    let head = parse_qpoint_fields(x, y, z, w, dir);
    let mut bad = head.is_none();
    if bad {
        r.warn(format!("malformed q-point line '{}'", text.trim()));
    }

    let mut eigenvalues = Vec::new();
    let mut ir_intensity = Vec::new();
    let mut raman_intensity = Vec::new();
    let mut rows = 0usize;
    loop {
        let Some(line) = r.next_line()? else {
            r.warn("truncated file: q-point block has no 'Phonon Eigenvectors' line");
            return Ok(QPointRead::Truncated);
        };
        if line.contains("Phonon Eigenvectors") {
            break;
        }
        rows += 1;
        if bad {
            continue;
        }
        // Column positions follow phonon.f90.
        let freq = parse_f64(field(line, 8, 23));
        let ir = optional_column(field(line, 31, 46));
        let raman = optional_column(field(line, 55, 70));
        match freq {
            Some(v) => eigenvalues.push(v),
            None => {
                bad = true;
                r.warn("unreadable eigenvalue (overflow or malformed); q-point dropped");
                continue;
            }
        }
        match ir {
            Some(Some(v)) => ir_intensity.push(v),
            Some(None) => r.warn("unreadable IR intensity (overflow or malformed); value skipped"),
            None => {}
        }
        match raman {
            Some(Some(v)) => raman_intensity.push(v),
            Some(None) => {
                r.warn("unreadable Raman intensity (overflow or malformed); value skipped")
            }
            None => {}
        }
    }

    if rows != branches {
        return Err(r.syntax_error(format!(
            "malformed phonon frequencies: expected {branches} branches, received {rows}"
        )));
    }
    match (bad, head) {
        (false, Some((qpt, weight, dir))) => Ok(QPointRead::Complete(PhononFileQPoint {
            qpt,
            weight,
            dir,
            eigenvalues,
            ir_intensity,
            raman_intensity,
            eigenvectors: Vec::new(),
        })),
        _ => Ok(QPointRead::Discarded),
    }
}

/// Parse the fields of a q-point line: `q-pt= <n> x y z weight [dx dy dz]`.
fn parse_qpoint_fields(
    x: &str,
    y: &str,
    z: &str,
    w: &str,
    dir: &[&str],
) -> Option<(ThreeVector, f64, Option<ThreeVector>)> {
    let qpt = [parse_f64(x)?, parse_f64(y)?, parse_f64(z)?];
    let weight = parse_f64(w)?;
    let dir = if dir.is_empty() {
        None
    } else {
        let vals: Vec<f64> = dir.iter().map(|t| parse_f64(t)).collect::<Option<_>>()?;
        Some(ThreeVector::try_from(vals).ok()?)
    };
    Some((qpt, weight, dir))
}

/// Read the eigenvector rows up to and including the one containing `end_marker`.
fn read_eigenvectors<R: BufRead>(
    r: &mut LineReader<R>,
    end_marker: &str,
    expected: usize,
) -> Result<EigenvectorRead, ParseError> {
    let mut vectors = Vec::new();
    let mut bad = false;
    let mut rows = 0usize;
    loop {
        let Some(line) = r.next_line()? else {
            r.warn("truncated file: eigenvector block has no closing row");
            return Ok(EigenvectorRead::Truncated);
        };
        let ends = line.contains(end_marker);
        rows += 1;
        match eigenvector_row(line) {
            Some(v) => vectors.push(v),
            None if !bad => {
                bad = true;
                r.warn("unreadable eigenvector row (overflow or malformed); q-point dropped");
            }
            None => {}
        }
        if ends {
            break;
        }
    }
    if rows != expected {
        return Err(r.syntax_error(format!(
            "malformed eigenvectors: expected {expected} rows, received {rows}"
        )));
    }
    if bad {
        Ok(EigenvectorRead::Discarded)
    } else {
        Ok(EigenvectorRead::Complete(vectors))
    }
}

/// `<mode> <ion> Xre Xim Yre Yim Zre Zim`.
fn eigenvector_row(line: &str) -> Option<ComplexThreeVector> {
    let vals: Vec<f64> = line
        .split_whitespace()
        .skip(2)
        .map(parse_f64)
        .collect::<Option<_>>()?;
    let [xr, xi, yr, yi, zr, zi] = <[f64; 6]>::try_from(vals).ok()?;
    Some([
        Complex::new(xr, xi),
        Complex::new(yr, yi),
        Complex::new(zr, zi),
    ])
}

/// `None` for a blank column, `Some(None)` for an unreadable one, else the value.
fn optional_column(s: &str) -> Option<Option<f64>> {
    (!s.trim().is_empty()).then(|| parse_f64(s))
}

/// Python-style `line[start:end]`: never panics and is clipped to the line.
fn field(line: &str, start: usize, end: usize) -> &str {
    let end = end.min(line.len());
    let start = start.min(end);
    line.get(start..end).unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Severity;

    const HEADER: &[&str] = &[
        "BEGIN header",
        " Number of ions 1",
        " Number of branches 3",
        " Number of wavevectors 2",
        " Unit cell vectors (A)",
        " 1 0 0",
        " 0 1 0",
        " 0 0 1",
        " Fractional Co-ordinates",
        " 1     0.000000    0.000000    0.000000   Si        28.000000",
        "END header",
    ];

    fn file(parts: &[&[&str]]) -> String {
        parts
            .iter()
            .flat_map(|p| p.iter())
            .map(|l| format!("{l}\n"))
            .collect()
    }

    fn parse(s: &str) -> Result<ParseOutput<PhononData>, ParseError> {
        parse_phonon_str(s, &ParseOptions::default())
    }

    #[test]
    fn q_point_optional_columns_and_dir() {
        let text = file(&[
            HEADER,
            &[
                "     q-pt=    1    0.5  0.0  0.0  0.25 0.1 0.2 0.3",
                "       1      10.000000              1.5000000",
                "       2      20.000000",
                "       3      30.000000             *********",
                "                        Phonon Eigenvectors",
                "Mode Ion                X",
                "   1   1  1.0 0.5  0.0 0.0  0.0 0.0",
                "   2   1  0.0 0.0  1.0 0.0  0.0 0.0",
                "   3   1  0.0 0.0  0.0 0.0  1.0 0.0",
            ],
        ]);
        let out = parse(&text).unwrap();
        let qp = &out.data.qpts[0];
        assert_eq!(qp.qpt, [0.5, 0.0, 0.0]);
        assert_eq!(qp.dir, Some([0.1, 0.2, 0.3]));
        assert_eq!(qp.eigenvalues, vec![10.0, 20.0, 30.0]);
        assert_eq!(qp.ir_intensity, vec![1.5]);
        assert!(qp.raman_intensity.is_empty());
        assert_eq!(qp.eigenvectors.len(), 3);
        assert_eq!(qp.eigenvectors[0][0], Complex::new(1.0, 0.5));
        assert_eq!(out.warnings.len(), 1);
        assert_eq!(out.warnings[0].severity, Severity::Warning);
    }

    #[test]
    fn ir_and_raman_columns_are_read() {
        let text = file(&[
            HEADER,
            &[
                "     q-pt=    1    0.0  0.0  0.0  0.5",
                "       1      10.000000              1.5000000         2.25",
                "       2      20.000000",
                "       3      30.000000",
                "                        Phonon Eigenvectors",
                "Mode Ion                X",
                "   1   1  1.0 0.0  0.0 0.0  0.0 0.0",
                "   2   1  1.0 0.0  0.0 0.0  0.0 0.0",
                "   3   1  1.0 0.0  0.0 0.0  0.0 0.0",
            ],
        ]);
        let out = parse(&text).unwrap();
        let qp = &out.data.qpts[0];
        assert_eq!(qp.ir_intensity, vec![1.5]);
        assert_eq!(qp.raman_intensity, vec![2.25]);
        assert!(qp.dir.is_none());
        assert!(out.warnings.is_empty());
    }

    #[test]
    fn wrong_branch_count_is_an_error() {
        let text = file(&[
            HEADER,
            &[
                "     q-pt=    1    0.0  0.0  0.0  0.5",
                "       1      10.000000",
                "                        Phonon Eigenvectors",
            ],
        ]);
        assert!(parse(&text).is_err());
    }

    #[test]
    fn truncated_block_keeps_completed_q_points() {
        let text = file(&[
            HEADER,
            &[
                "     q-pt=    1    0.0  0.0  0.0  0.5",
                "       1      10.000000",
                "       2      20.000000",
                "       3      30.000000",
                "                        Phonon Eigenvectors",
                "Mode Ion                X",
                "   1   1  1.0 0.0  0.0 0.0  0.0 0.0",
                "   2   1  1.0 0.0  0.0 0.0  0.0 0.0",
                "   3   1  1.0 0.0  0.0 0.0  0.0 0.0",
                "     q-pt=    2    0.5  0.0  0.0  0.5",
                "       1      10.000000",
            ],
        ]);
        let out = parse(&text).unwrap();
        assert_eq!(out.data.qpts.len(), 1);
        assert_eq!(out.warnings.len(), 1);
    }

    #[test]
    fn missing_header_is_an_error() {
        assert!(parse("q-pt= 1 0 0 0 0.5\n").is_err());
        assert!(parse("\n").is_err());
    }
}
