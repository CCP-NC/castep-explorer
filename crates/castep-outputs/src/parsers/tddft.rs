//! `.tddft` files: time-dependent DFT output with the header, the
//! Kohn-Sham band characterisation of each excited state and the spectroscopic data.

use std::io::BufRead;

use serde::{Deserialize, Serialize};

use crate::error::{ParseError, ParseOptions, ParseOutput};
use crate::num::{floats_n, parse_f64, parse_usize};
use crate::reader::LineReader;
use crate::types::{AtomEntry, Complex, ComplexThreeVector, ThreeByThreeMatrix, ThreeVector};

/// Overlap between one occupied and one unoccupied Kohn-Sham band.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct TddftOverlapPair {
    /// Occupied band index.
    pub occ: usize,
    /// Unoccupied band index.
    pub unocc: usize,
    /// Overlap weight (dimensionless).
    pub overlap: f64,
}

/// Band overlaps of one excited state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct TddftOverlap {
    /// Occupied/unoccupied band pairs in file order.
    pub pairs: Vec<TddftOverlapPair>,
    /// Total overlap of the state (dimensionless).
    pub total: f64,
}

/// Spectroscopic data for one excitation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct TddftSpectroData {
    /// Excitation energy in eV.
    pub energy: f64,
    /// Excitation character, e.g. `Singlet`, `Doublet` or `unknown`.
    pub characterisation: String,
    /// Whether the excitation is converged.
    pub converged: bool,
    /// Transition dipole vectors (x, y, z) as complex numbers.
    pub dipoles: ComplexThreeVector,
}

/// Contents of a `.tddft` file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct TddftData {
    /// Unit cell vectors in Angstrom.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_cell: Option<ThreeByThreeMatrix>,
    /// Atom positions (fractional) from the header, in file order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub coords: Vec<AtomEntry<ThreeVector>>,
    /// Values from the `Higest occupied band` header line. Upstream matches this
    /// misspelling, so the correctly spelled `Highest occupied band` lines are not captured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highest_occupied_band: Option<Vec<f64>>,
    /// Band overlaps per excited state, in file order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overlap: Vec<TddftOverlap>,
    /// Spectroscopic data per excitation, in file order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spectroscopic_data: Vec<TddftSpectroData>,
}

/// `<atom> <index> <x> <y> <z>`, with the species starting upper case.
fn parse_atom_vector(line: &str) -> Option<AtomEntry<ThreeVector>> {
    let toks: Vec<&str> = line.split_whitespace().collect();
    let [spec, index, x, y, z] = toks.as_slice() else {
        return None;
    };
    if !spec.starts_with(|c: char| c.is_ascii_uppercase()) {
        return None;
    }
    Some(AtomEntry {
        species: (*spec).to_owned(),
        index: parse_usize(index)?,
        value: [parse_f64(x)?, parse_f64(y)?, parse_f64(z)?],
    })
}

fn parse_header<R: BufRead>(r: &mut LineReader<R>, data: &mut TddftData) -> Result<(), ParseError> {
    while let Some(line) = r.next_line()? {
        if line.contains("END header") {
            return Ok(());
        }
        if line.contains("Unit cell vectors") {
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
        } else if let Some(atom) = parse_atom_vector(line) {
            data.coords.push(atom);
        } else if line.contains("Higest occupied band") {
            data.highest_occupied_band =
                Some(line.split_whitespace().filter_map(parse_f64).collect());
        }
    }
    r.warn("truncated header block: END header not found");
    Ok(())
}

/// `<occ> --> <unocc> <overlap>` after a state index.
fn parse_overlap_pair(line: &str) -> Option<TddftOverlapPair> {
    let toks: Vec<&str> = line.split_whitespace().collect();
    let [_state, occ, arrow, unocc, overlap] = toks.as_slice() else {
        return None;
    };
    if *arrow != "-->" {
        return None;
    }
    Some(TddftOverlapPair {
        occ: parse_usize(occ)?,
        unocc: parse_usize(unocc)?,
        overlap: parse_f64(overlap)?,
    })
}

fn parse_overlap_block<R: BufRead>(
    r: &mut LineReader<R>,
    overlaps: &mut Vec<TddftOverlap>,
) -> Result<(), ParseError> {
    let mut pairs: Vec<TddftOverlapPair> = Vec::new();
    while let Some(line) = r.next_line()? {
        if line.contains("END Characterisation of states as Kohn-Sham bands") {
            return Ok(());
        }
        if let Some(pair) = parse_overlap_pair(line) {
            match pairs
                .iter_mut()
                .find(|p| p.occ == pair.occ && p.unocc == pair.unocc)
            {
                Some(existing) => existing.overlap = pair.overlap,
                None => pairs.push(pair),
            }
        } else if line.trim_start().starts_with("Total overlap for state") {
            match line.split_whitespace().rev().find_map(parse_f64) {
                Some(total) => overlaps.push(TddftOverlap {
                    pairs: std::mem::take(&mut pairs),
                    total,
                }),
                None => r.warn("total overlap line without a value"),
            }
        }
    }
    r.warn("truncated Characterisation block: END marker not found");
    Ok(())
}

/// `<state> <energy> <Characterisation> <Yes|No> <dipoles...>`; dipole values
/// are real/imaginary pairs, possibly wrapped in parentheses.
fn parse_spectro_line(line: &str) -> Option<TddftSpectroData> {
    let mut it = line.split_whitespace();
    let _state = it.next()?;
    let energy = parse_f64(it.next()?)?;
    let characterisation = it.next()?.to_owned();
    let converged = match it.next()? {
        "Yes" => true,
        "No" => false,
        _ => return None,
    };
    let vals: Vec<f64> = it
        .flat_map(|t| t.split(['(', ')']))
        .filter(|t| !t.is_empty())
        .map(parse_f64)
        .collect::<Option<_>>()?;
    let dipoles: ComplexThreeVector = vals
        .chunks_exact(2)
        .filter_map(|c| match c {
            [re, im] => Some(Complex::new(*re, *im)),
            _ => None,
        })
        .collect::<Vec<_>>()
        .try_into()
        .ok()?;
    if vals.len() != 6 {
        return None;
    }
    Some(TddftSpectroData {
        energy,
        characterisation,
        converged,
        dipoles,
    })
}

fn parse_spectro_block<R: BufRead>(
    r: &mut LineReader<R>,
    out: &mut Vec<TddftSpectroData>,
) -> Result<(), ParseError> {
    while let Some(line) = r.next_line()? {
        if line.contains("END TDDFT Spectroscopic Data") {
            return Ok(());
        }
        let is_state = line
            .split_whitespace()
            .next()
            .is_some_and(|t| t.bytes().all(|b| b.is_ascii_digit()));
        if !is_state {
            continue;
        }
        match parse_spectro_line(line) {
            Some(s) => out.push(s),
            None => r.warn("malformed TDDFT spectroscopic data line skipped"),
        }
    }
    r.warn("truncated TDDFT Spectroscopic Data block: END marker not found");
    Ok(())
}

pub fn parse_tddft_reader<R: BufRead>(
    reader: R,
    options: &ParseOptions,
) -> Result<ParseOutput<TddftData>, ParseError> {
    let mut r = LineReader::new(reader);
    let mut data = TddftData::default();
    let mut found = false;

    while let Some(line) = r.next_line()? {
        if line.contains("BEGIN header") {
            found = true;
            parse_header(&mut r, &mut data)?;
        } else if line.contains("BEGIN Characterisation of states as Kohn-Sham bands") {
            found = true;
            parse_overlap_block(&mut r, &mut data.overlap)?;
        } else if line.contains("BEGIN TDDFT Spectroscopic Data") {
            found = true;
            parse_spectro_block(&mut r, &mut data.spectroscopic_data)?;
        }
    }

    if !found {
        return Err(r.eof_error("no TDDFT header, overlap or spectroscopic block found"));
    }
    ParseOutput::finish(data, r.take_warnings(), options)
}

super::text_entry_points!(
    parse_tddft_reader,
    parse_tddft_str,
    parse_tddft_bytes,
    TddftData
);
