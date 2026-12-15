//! `.epme_bin` files: electron-phonon coupling matrix elements written by CASTEP
//! as Fortran unformatted records.

use std::io::Read;

use serde::{Deserialize, Serialize};

use super::fortran::FortranReader;
use crate::error::{ParseError, ParseOptions, ParseOutput};
use crate::types::{AtomEntry, Complex, ThreeByThreeMatrix, ThreeVector};

/// Electron-phonon coupling data from a `.epme_bin` file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct EpmeBinData {
    /// File format version.
    pub version: usize,
    /// Number of ions in the cell.
    pub n_ions: usize,
    /// Number of bands.
    pub n_bands: usize,
    /// Number of spin channels.
    pub n_spins: usize,
    /// Number of k-point transition pairs.
    pub n_kpoint_pairs: usize,
    /// Fermi energy in Hartree.
    pub fermi_energy: f64,
    /// Unit cell matrix in Bohr, the nine stored reals in row-major order.
    pub real_lattice: ThreeByThreeMatrix,
    /// Ion positions as stored in the file, in file order.
    pub ions: Vec<AtomEntry<ThreeVector>>,
    /// Band data per `(ns, nk)` k-point, in file order.
    pub kpoints: Vec<EpmeKPoint>,
    /// Phonon coupling blocks, one per k-point pair, in file order.
    pub phonons: Vec<EpmePhonon>,
}

/// Band data of one spin channel and k-point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct EpmeKPoint {
    /// 1-based spin index.
    pub ns: usize,
    /// 1-based k-point index.
    pub nk: usize,
    /// Number of bands in the k-point.
    pub n_bands: usize,
    /// Lowest band index included.
    pub min_band: usize,
    /// Eigenvalues in Hartree.
    pub eigenvalues: Vec<f64>,
    /// Band velocities.
    pub velocities: Vec<f64>,
}

/// Phonon coupling for one k-point pair.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct EpmePhonon {
    /// Initial and final 1-based k-point indices.
    pub kpts: [usize; 2],
    /// Phonon frequencies.
    pub frequencies: Vec<f64>,
    /// Phonon eigenvector components.
    pub modes: Vec<Complex>,
    /// Electron-phonon matrix elements.
    pub matrix_elements: Vec<Complex>,
}

pub fn parse_epme_bin_reader<R: Read>(
    mut reader: R,
    options: &ParseOptions,
) -> Result<ParseOutput<EpmeBinData>, ParseError> {
    let mut input = Vec::new();
    reader.read_to_end(&mut input)?;
    parse_epme_bin_bytes(&input, options)
}

pub fn parse_epme_bin_bytes(
    input: &[u8],
    options: &ParseOptions,
) -> Result<ParseOutput<EpmeBinData>, ParseError> {
    let mut r = FortranReader::new(input)?;
    let _file_type = r.read_str("_FILE_TYPE")?;
    let version = r.read_usize("version")?;
    let _header = r.read_str("_HEADER")?;
    let n_spins = r.read_usize("n_spins")?;
    let fermi_energy = r.read_f64("fermi_energy")?;

    expect_block(&mut r, "ATOM")?;
    let n_ions = r.read_usize("n_ions")?;
    let real_lattice = to_matrix(r.read_f64s("real_lattice")?, &r)?;
    let mut ions = Vec::new();
    for _ in 0..n_ions {
        let index = r.read_usize("ion index")?;
        let species = r.read_str("ion species")?;
        let value = to_vector(r.read_f64s("ion position")?, &r)?;
        ions.push(AtomEntry {
            species: species.trim().to_owned(),
            index,
            value,
        });
    }

    expect_block(&mut r, "KPOINT")?;
    let n_kpoint_pairs = r.read_usize("n_kpoint_pairs")? / 2;
    let n_bands = r.read_usize("n_bands")?;
    let total = n_spins
        .checked_mul(n_kpoint_pairs)
        .and_then(|x| x.checked_mul(2))
        .ok_or_else(|| r.syntax("k-point count overflows"))?;
    let mut kpoints = Vec::new();
    for _ in 0..total {
        kpoints.push(EpmeKPoint {
            ns: r.read_usize("ns")?,
            nk: r.read_usize("nk")?,
            n_bands: r.read_usize("n_bands")?,
            min_band: r.read_usize("min_band")?,
            eigenvalues: r.read_f64s("eigenvalues")?,
            velocities: r.read_f64s("velocities")?,
        });
    }

    expect_block(&mut r, "EPCOUPLING")?;
    let coupling_pairs = r.read_usize("EPCOUPLING n_kpoint_pairs")?;
    let coupling_bands_sq = r.read_usize("EPCOUPLING n_bands")?;
    if coupling_pairs != n_kpoint_pairs {
        return Err(
            r.syntax("Number of kpoint pairs doesn't match between EPCOUPLING and KPOINTS.")
        );
    }
    if !is_sqrt_of(n_bands, coupling_bands_sq) {
        return Err(r.syntax("Number of bands doesn't match between EPCOUPLING and KPOINTS."));
    }

    let mut phonons = Vec::new();
    for kept in 0..n_kpoint_pairs {
        match read_phonon(&mut r) {
            Ok(phonon) => phonons.push(phonon),
            Err(ParseError::UnexpectedEof { .. }) => {
                r.warn(format!(
                    "input ends inside a phonon block: kept {kept} of {n_kpoint_pairs}"
                ));
                break;
            }
            Err(err) => return Err(err),
        }
    }

    let data = EpmeBinData {
        version,
        n_ions,
        n_bands,
        n_spins,
        n_kpoint_pairs,
        fermi_energy,
        real_lattice,
        ions,
        kpoints,
        phonons,
    };
    ParseOutput::finish(data, r.take_warnings(), options)
}

fn expect_block(r: &mut FortranReader, name: &str) -> Result<(), ParseError> {
    let found = r.read_str(name)?;
    if found.trim_end() == name {
        Ok(())
    } else {
        Err(r.syntax(format!("expected the {name} block, found {found:?}")))
    }
}

fn read_phonon(r: &mut FortranReader) -> Result<EpmePhonon, ParseError> {
    let _nq = r.read_i32("_nq")?;
    let _nb = r.read_i32("_nb")?;
    let _nb2 = r.read_i32("_nb2")?;
    let kpts = r.read_usizes("kpts")?;
    let kpts = <[usize; 2]>::try_from(kpts).map_err(|_| r.syntax("kpts must hold two indices"))?;
    Ok(EpmePhonon {
        kpts,
        frequencies: r.read_f64s("frequencies")?,
        modes: r.read_complexes("modes")?,
        matrix_elements: r.read_complexes("matrix_elements")?,
    })
}

/// `isqrt(x) == root` without overflow: `root² <= x < (root + 1)²`.
fn is_sqrt_of(root: usize, x: usize) -> bool {
    let Some(sq) = root.checked_mul(root) else {
        return false;
    };
    if sq > x {
        return false;
    }
    match root.checked_add(1).and_then(|n| n.checked_mul(n)) {
        Some(next) => x < next,
        None => true,
    }
}

fn to_matrix(values: Vec<f64>, r: &FortranReader) -> Result<ThreeByThreeMatrix, ParseError> {
    let arr =
        <[f64; 9]>::try_from(values).map_err(|_| r.syntax("real_lattice must hold nine values"))?;
    let [a, b, c, d, e, f, g, h, i] = arr;
    Ok([[a, b, c], [d, e, f], [g, h, i]])
}

fn to_vector(values: Vec<f64>, r: &FortranReader) -> Result<ThreeVector, ParseError> {
    <[f64; 3]>::try_from(values).map_err(|_| r.syntax("ion position must hold three values"))
}
