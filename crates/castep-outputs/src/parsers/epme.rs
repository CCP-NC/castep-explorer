//! `.epme` files: electron-phonon coupling matrix elements between band pairs
//! at a pair of k-points, one row per (phonon branch, initial band, final band).

use std::io::BufRead;

use serde::{Deserialize, Serialize};

use crate::error::{ParseError, ParseOptions, ParseOutput};
use crate::num::{is_overflow, parse_f64, parse_usize};
use crate::reader::LineReader;
use crate::types::{Complex, ThreeVector};

/// Number of whitespace-separated columns in a data row:
/// `Ph index, Band_i, Band_f, ph_freq, E_i, E_f`, three velocity components for each
/// band, then the real and imaginary parts of the matrix element.
const ROW_COLUMNS: usize = 14;

/// One electron-phonon matrix element row of a `.epme` file.
///
/// Columns are read as labelled in the file header. Upstream `castep_outputs` mis-slices
/// the same columns (it takes `data[3:5]` as `e_i`/`e_f`, `data[5:8]` and `data[8:11]` as
/// the velocities and `data[11:13]` as the matrix element), so its output is shifted by
/// one column. This port intentionally differs from that.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct EpmeEntry {
    /// Initial k-point in fractional coordinates.
    pub kpt_i: ThreeVector,
    /// Final k-point in fractional coordinates.
    pub kpt_f: ThreeVector,
    /// Phonon branch index (1-based, as written in the file).
    pub ph_index: usize,
    /// Initial band index (1-based).
    pub band_i: usize,
    /// Final band index (1-based).
    pub band_f: usize,
    /// Phonon frequency (`ph_freq`) in atomic units.
    pub ph_freq: f64,
    /// Initial band energy (`E_i`) in Hartree.
    pub e_i: f64,
    /// Final band energy (`E_f`) in Hartree.
    pub e_f: f64,
    /// Velocities of band 1 and band 2 in atomic units, each a Cartesian three-vector.
    pub velocity: [ThreeVector; 2],
    /// Electron-phonon matrix element in atomic units, from the last two columns
    /// (real and imaginary parts).
    pub e_p_matrix: Complex,
}

/// Contents of a `.epme` file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct EpmeData {
    /// File format version.
    pub version: usize,
    /// Unit cell volume in Bohr³ (atomic units).
    pub volume: f64,
    /// Fermi energy in Hartree.
    pub fermi_energy: f64,
    /// Number of bands.
    pub n_bands: usize,
    /// Number of phonon branches.
    pub n_branches: usize,
    /// Matrix elements in file order. Rows that are malformed or overflowed are dropped.
    pub data: Vec<EpmeEntry>,
}

pub fn parse_epme_reader<R: BufRead>(
    reader: R,
    options: &ParseOptions,
) -> Result<ParseOutput<EpmeData>, ParseError> {
    let mut r = LineReader::new(reader);

    let _title = next_header_line(&mut r)?;
    let version = header_value(&mut r, "version", parse_usize)?;
    let _units = next_header_line(&mut r)?;
    let volume = header_value(&mut r, "unit cell volume", parse_f64)?;
    let fermi_energy = header_value(&mut r, "Fermi energy", parse_f64)?;
    let n_bands = header_value(&mut r, "number of bands", parse_usize)?;
    let n_branches = header_value(&mut r, "number of phonon branches", parse_usize)?;

    let mut data = EpmeData {
        version,
        volume,
        fermi_energy,
        n_bands,
        n_branches,
        data: Vec::new(),
    };

    let mut kpts: Option<(ThreeVector, ThreeVector)> = None;
    while let Some(line) = r.next_line()? {
        if line.starts_with("Electron-Phonon coupling") {
            kpts = parse_kpoint_pair(line);
            if kpts.is_none() {
                r.warn("malformed k-point pair line; following rows skipped");
            }
            // Column titles follow the k-point line.
            r.next_line()?;
            continue;
        }
        if line.trim().is_empty() {
            continue;
        }
        let Some((kpt_i, kpt_f)) = kpts else {
            r.warn("data row before any k-point pair line; skipped");
            continue;
        };
        match parse_row(line, kpt_i, kpt_f) {
            Ok(entry) => data.data.push(entry),
            Err(message) => r.warn(message),
        }
    }

    ParseOutput::finish(data, r.take_warnings(), options)
}

super::text_entry_points!(
    parse_epme_reader,
    parse_epme_str,
    parse_epme_bytes,
    EpmeData
);

/// Next line of the fixed-length header, or an EOF error if the file ends first.
fn next_header_line<R: BufRead>(r: &mut LineReader<R>) -> Result<String, ParseError> {
    match r.next_line()? {
        Some(line) => Ok(line.to_owned()),
        None => Err(r.eof_error("file ends inside the EPME header")),
    }
}

/// Read a header line of the form `<label> <value>` and parse its last token.
fn header_value<R: BufRead, T>(
    r: &mut LineReader<R>,
    what: &str,
    parse: fn(&str) -> Option<T>,
) -> Result<T, ParseError> {
    let line = next_header_line(r)?;
    match line.split_whitespace().last().and_then(parse) {
        Some(v) => Ok(v),
        None => Err(r.syntax_error(format!("cannot read {what} from '{}'", line.trim()))),
    }
}

/// `Electron-Phonon coupling matrix elements between kpoints (x y z) and (x y z)`
fn parse_kpoint_pair(line: &str) -> Option<(ThreeVector, ThreeVector)> {
    let (_, rest) = line.split_once("kpoints")?;
    let vals: Vec<f64> = rest
        .split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | ','))
        .filter_map(parse_f64)
        .collect();
    let [a, b, c, d, e, f] = <[f64; 6]>::try_from(vals).ok()?;
    Some(([a, b, c], [d, e, f]))
}

/// One data row: `ph band_i band_f ph_freq E_i E_f vx vy vz vx vy vz Re Im`.
/// Columns after the fourteenth are ignored.
fn parse_row(line: &str, kpt_i: ThreeVector, kpt_f: ThreeVector) -> Result<EpmeEntry, String> {
    let toks: Vec<&str> = line.split_whitespace().collect();
    let Some(cols) = toks.get(..ROW_COLUMNS) else {
        return Err(format!(
            "row has {} of {ROW_COLUMNS} columns (truncated?); skipped",
            toks.len()
        ));
    };
    if cols.iter().any(|t| is_overflow(t)) {
        return Err("overflow ('*') in EPME row; row skipped".to_owned());
    }
    let Ok(cols) = <[&str; ROW_COLUMNS]>::try_from(cols) else {
        return Err("malformed EPME row; skipped".to_owned());
    };
    let [ph, bi, bf, freq, ei, ef, v1x, v1y, v1z, v2x, v2y, v2z, re, im] = cols;
    let entry = (|| {
        Some(EpmeEntry {
            kpt_i,
            kpt_f,
            ph_index: parse_usize(ph)?,
            band_i: parse_usize(bi)?,
            band_f: parse_usize(bf)?,
            ph_freq: parse_f64(freq)?,
            e_i: parse_f64(ei)?,
            e_f: parse_f64(ef)?,
            velocity: [
                [parse_f64(v1x)?, parse_f64(v1y)?, parse_f64(v1z)?],
                [parse_f64(v2x)?, parse_f64(v2y)?, parse_f64(v2z)?],
            ],
            e_p_matrix: Complex::new(parse_f64(re)?, parse_f64(im)?),
        })
    })();
    entry.ok_or_else(|| "malformed EPME row; skipped".to_owned())
}
