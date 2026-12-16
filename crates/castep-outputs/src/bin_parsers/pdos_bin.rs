//! `.pdos_bin` files: orbital projection weights for projected density of states,
//! written by CASTEP as Fortran unformatted records.

use std::io::Read;

use serde::{Deserialize, Serialize};

use super::fortran::FortranReader;
use crate::error::{ParseError, ParseOptions, ParseOutput};
use crate::types::ThreeVector;

/// Padding may inflate `weights` to at most this many times the input size.
const MAX_PADDING_FACTOR: usize = 64;

/// Orbital projection weights from a `.pdos_bin` file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct PdosBinData {
    /// File format version.
    pub version: f64,
    /// Free-text title with the Fortran blank padding trimmed.
    pub header: String,
    /// Number of k-points held in the arrays below. Smaller than the count in the
    /// file when the input is truncated.
    pub num_kpoints: usize,
    /// Number of spin channels (1 or 2).
    pub num_spins: usize,
    /// Number of projected atomic orbitals.
    pub num_popn_orb: usize,
    /// Largest number of bands of any k-point and spin.
    pub max_eigenvalues: usize,
    /// 1-based species index of each orbital, species ordered by ascending atomic number.
    pub species: Vec<usize>,
    /// 1-based index of each orbital's ion within its species.
    pub ion: Vec<usize>,
    /// Angular momentum channel of each orbital: 0 = s, 1 = p, 2 = d, 3 = f.
    pub am_channel: Vec<usize>,
    /// 1-based k-point index as written in the file.
    pub kpoint_indices: Vec<usize>,
    /// K-point positions in fractional coordinates.
    pub kpoints: Vec<ThreeVector>,
    /// Number of bands for each k-point and spin, flat `[ik * num_spins + is]`.
    pub num_eigenvalues: Vec<usize>,
    /// Weights, flat row-major `[((ik * num_spins + is) * max_eigenvalues + ib) * num_popn_orb + io]`,
    /// zero-padded where a k-point and spin has fewer than `max_eigenvalues` bands.
    pub weights: Vec<f64>,
}

pub fn parse_pdos_bin_reader<R: Read>(
    mut reader: R,
    options: &ParseOptions,
) -> Result<ParseOutput<PdosBinData>, ParseError> {
    let mut input = Vec::new();
    reader.read_to_end(&mut input)?;
    parse_pdos_bin_bytes(&input, options)
}

pub fn parse_pdos_bin_bytes(
    input: &[u8],
    options: &ParseOptions,
) -> Result<ParseOutput<PdosBinData>, ParseError> {
    let mut r = FortranReader::new(input)?;
    let version = r.read_f64("version")?;
    let header = r.read_str("header")?.trim().to_owned();
    let declared_kpoints = r.read_usize("num_kpoints")?;
    let num_spins = r.read_usize("num_spins")?;
    let num_popn_orb = r.read_usize("num_popn_orb")?;
    let max_eigenvalues = r.read_usize("max_eigenvalues")?;
    if !(1..=2).contains(&num_spins) {
        return Err(r.syntax(format!("num_spins must be 1 or 2, found {num_spins}")));
    }
    let species = orbital_table(&mut r, "species", num_popn_orb)?;
    let ion = orbital_table(&mut r, "ion", num_popn_orb)?;
    let am_channel = orbital_table(&mut r, "am_channel", num_popn_orb)?;

    let max_weights = (input.len() / 8 + 1).saturating_mul(MAX_PADDING_FACTOR);
    let layout = Layout {
        num_spins,
        num_popn_orb,
        max_eigenvalues,
    };
    let mut kpoint_indices = Vec::new();
    let mut kpoints = Vec::new();
    let mut num_eigenvalues = Vec::new();
    let mut weights = Vec::new();
    for _ in 0..declared_kpoints {
        let budget = max_weights.saturating_sub(weights.len());
        let block = match read_kpoint(&mut r, &layout, budget) {
            Ok(block) => block,
            Err(ParseError::UnexpectedEof { .. }) => {
                r.warn(format!(
                    "input ends inside a k-point block: kept {} of {declared_kpoints}",
                    kpoints.len()
                ));
                break;
            }
            Err(err) => return Err(err),
        };
        kpoint_indices.push(block.index);
        kpoints.push(block.position);
        num_eigenvalues.extend(block.num_eigenvalues);
        weights.extend(block.weights);
    }

    let data = PdosBinData {
        version,
        header,
        num_kpoints: kpoints.len(),
        num_spins,
        num_popn_orb,
        max_eigenvalues,
        species,
        ion,
        am_channel,
        kpoint_indices,
        kpoints,
        num_eigenvalues,
        weights,
    };
    ParseOutput::finish(data, r.take_warnings(), options)
}

struct Layout {
    num_spins: usize,
    num_popn_orb: usize,
    max_eigenvalues: usize,
}

struct KPointBlock {
    index: usize,
    position: ThreeVector,
    num_eigenvalues: Vec<usize>,
    weights: Vec<f64>,
}

fn orbital_table(
    r: &mut FortranReader,
    what: &str,
    num_popn_orb: usize,
) -> Result<Vec<usize>, ParseError> {
    let values = r.read_usizes(what)?;
    if values.len() == num_popn_orb {
        Ok(values)
    } else {
        Err(r.syntax(format!(
            "{what}: expected {num_popn_orb} entries, found {}",
            values.len()
        )))
    }
}

/// One k-point with all its spins, padded to `max_eigenvalues` bands per spin.
/// `budget` bounds the number of weights it may add.
fn read_kpoint(
    r: &mut FortranReader,
    layout: &Layout,
    budget: usize,
) -> Result<KPointBlock, ParseError> {
    let endian = r.endian();
    let head = r.expect_record("k-point")?;
    let (Some(index), Some(position)) = (
        head.get(..4)
            .and_then(|b| endian.i32s(b))
            .and_then(|v| v.first().copied()),
        head.get(4..)
            .and_then(|b| endian.f64s(b))
            .and_then(|v| ThreeVector::try_from(v).ok()),
    ) else {
        return Err(r.syntax("k-point record must hold an integer and three reals"));
    };
    let index =
        usize::try_from(index).map_err(|_| r.syntax(format!("k-point: negative index {index}")))?;

    let per_spin = layout
        .max_eigenvalues
        .checked_mul(layout.num_popn_orb)
        .ok_or_else(|| r.syntax("max_eigenvalues x num_popn_orb overflows"))?;
    let mut num_eigenvalues = Vec::new();
    let mut weights: Vec<f64> = Vec::new();
    for _ in 0..layout.num_spins {
        let _spin = r.read_usize("spin index")?;
        let n = r.read_usize("num_eigenvalues")?;
        if n > layout.max_eigenvalues {
            return Err(r.syntax(format!(
                "num_eigenvalues {n} exceeds max_eigenvalues {}",
                layout.max_eigenvalues
            )));
        }
        if weights.len().saturating_add(per_spin) > budget {
            return Err(r.syntax(
                "padded weights would be far larger than the input; max_eigenvalues is probably corrupt",
            ));
        }
        let start = weights.len();
        for _ in 0..n {
            let row = r.read_f64s("weights")?;
            if row.len() != layout.num_popn_orb {
                return Err(r.syntax(format!(
                    "weights: expected {} values, found {}",
                    layout.num_popn_orb,
                    row.len()
                )));
            }
            weights.extend(row);
        }
        weights.resize(start + per_spin, 0.0);
        num_eigenvalues.push(n);
    }
    Ok(KPointBlock {
        index,
        position,
        num_eigenvalues,
        weights,
    })
}
