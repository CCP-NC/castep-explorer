//! `.cst_esp` files: the electrostatic potential on the FFT grid, written by
//! CASTEP as Fortran unformatted records.

use std::io::Read;

use serde::{Deserialize, Serialize};

use super::fortran::FortranReader;
use crate::error::{ParseError, ParseOptions, ParseOutput};
use crate::types::Complex;

/// Electrostatic potential from a `.cst_esp` file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct CstEspData {
    /// Number of spin channels in the run.
    pub n_spins: usize,
    /// Grid size as written in the file, `[nx, ny, nz]`.
    pub grid: Vec<usize>,
    /// Potential indexed `esp[ix][iy][iz]` (0-based), in complex Hartree-atomic units.
    pub esp: Vec<Vec<Vec<Complex>>>,
    /// Potential from the meta-GGA, indexed like `esp`. Present only when the file
    /// holds more than `grid[0]` x-planes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mgga: Option<Vec<Vec<Vec<Complex>>>>,
}

pub fn parse_cst_esp_reader<R: Read>(
    mut reader: R,
    options: &ParseOptions,
) -> Result<ParseOutput<CstEspData>, ParseError> {
    let mut input = Vec::new();
    reader.read_to_end(&mut input)?;
    parse_cst_esp_bytes(&input, options)
}

pub fn parse_cst_esp_bytes(
    input: &[u8],
    options: &ParseOptions,
) -> Result<ParseOutput<CstEspData>, ParseError> {
    let mut r = FortranReader::new(input)?;
    let n_spins = r.read_usize("n_spins")?;
    let grid = r.read_usizes("grid")?;
    let Some(&size) = grid.first() else {
        return Err(r.syntax("grid record is empty"));
    };

    let endian = r.endian();
    let mut x_planes: Vec<Vec<Vec<Complex>>> = Vec::new();
    let mut rows: Vec<Vec<Complex>> = Vec::new();
    let mut prev_nx = None;
    while let Some(rec) = r.next_record()? {
        let (Some(head), Some(body)) = (rec.get(..8), rec.get(8..)) else {
            return Err(r.syntax("ESP record is shorter than its (nx, ny) header"));
        };
        let Some([nx, _ny]) = endian.i32s(head).and_then(|v| <[i32; 2]>::try_from(v).ok()) else {
            return Err(r.syntax("ESP record header is not two integers"));
        };
        let Some(values) = endian.complexes(body) else {
            return Err(r.syntax("ESP record body is not complex data"));
        };
        if prev_nx.is_some_and(|prev| prev != nx) {
            x_planes.push(std::mem::take(&mut rows));
        }
        rows.push(values);
        prev_nx = Some(nx);
    }
    if !rows.is_empty() {
        x_planes.push(rows);
    }
    if x_planes.is_empty() {
        r.warn("no electrostatic potential records found");
    }

    let mgga = (x_planes.len() > size).then(|| x_planes.split_off(size));
    let data = CstEspData {
        n_spins,
        grid,
        esp: x_planes,
        mgga,
    };
    ParseOutput::finish(data, r.take_warnings(), options)
}
