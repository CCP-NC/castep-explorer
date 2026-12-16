//! Volumetric grid files `.den_fmt`, `.pot_fmt`, `.elf_fmt` and `.chdiff_fmt`.
//!
//! The four formats share one layout: a `BEGIN header` block holding the lattice,
//! `nspins` and the FFT grid, an `END header: data is "<a b c> <names>"` line naming
//! the value columns, then one row per grid point: `<a> <b> <c> <value>...`, with
//! the first index varying fastest. Values are stored flat per column in file order.

use std::io::BufRead;

use serde::{Deserialize, Serialize};

use crate::error::{ParseError, ParseOptions, ParseOutput};
use crate::num::{floats_n, is_overflow, parse_f64, parse_usize};
use crate::reader::LineReader;
use crate::types::{SixVector, ThreeByThreeMatrix, ThreeVector};

/// Which volumetric quantity a grid file holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
#[serde(rename_all = "snake_case")]
pub enum GridKind {
    /// Charge density (`.den_fmt`).
    DenFmt,
    /// Electrostatic potential (`.pot_fmt`).
    PotFmt,
    /// Electron localisation function (`.elf_fmt`).
    ElfFmt,
    /// Charge difference against superposed atomic densities (`.chdiff_fmt`).
    ChdiffFmt,
}

/// The `BEGIN header` block of a grid file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct GridHeader {
    /// Number of spin channels (1 unpolarised, 2 polarised).
    pub nspins: usize,
    /// Real-space lattice vectors as rows, in Angstrom.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_cell: Option<ThreeByThreeMatrix>,
    /// `[a, b, c, alpha, beta, gamma]`, lengths in Angstrom and angles in degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lattice_parameters: Option<SixVector>,
    /// Text between the quotes on the `END header` line, e.g. `<a b c> charge`.
    pub data_description: String,
}

/// One value column of a grid file, such as `charge` or `chi_alpha`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct GridColumn {
    /// Column name as written in the `END header` line.
    pub name: String,
    /// Values in file order (row-major with the first index fastest).
    pub values: Vec<f64>,
}

/// Contents of a `.den_fmt`, `.pot_fmt`, `.elf_fmt` or `.chdiff_fmt` file.
///
/// `columns` holds one flat array per value column named in the header. For
/// spin-polarised runs the header names one column per channel. A file that
/// stops early keeps the points read so far. Index triples are not stored
/// separately: point `n` sits at `flat_index` of its triple.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct GridData {
    /// Which format this file was parsed as.
    pub kind: GridKind,
    /// Header block contents.
    pub header: GridHeader,
    /// FFT grid dimensions `[nx, ny, nz]`.
    pub grid: [usize; 3],
    /// Value columns, in header order.
    pub columns: Vec<GridColumn>,
}

impl GridData {
    /// Number of grid points implied by `grid`.
    pub fn num_points(&self) -> usize {
        self.grid
            .iter()
            .fold(1usize, |acc, &n| acc.saturating_mul(n))
    }

    /// Position of the 0-based point `[i, j, k]` within a column's `values`
    /// (`i + nx * (j + ny * k)`), or `None` if outside the grid.
    pub fn flat_index(&self, [i, j, k]: [usize; 3]) -> Option<usize> {
        let [nx, ny, nz] = self.grid;
        if i >= nx || j >= ny || k >= nz {
            return None;
        }
        k.checked_mul(ny)?
            .checked_add(j)?
            .checked_mul(nx)?
            .checked_add(i)
    }

    /// Look up a value column by name.
    pub fn column(&self, name: &str) -> Option<&GridColumn> {
        self.columns.iter().find(|c| c.name == name)
    }
}

/// `[i, j, k]` (0-based) of the point at file position `n`, with `i` fastest.
fn implied_index(n: usize, grid: [usize; 3]) -> [usize; 3] {
    let [nx, ny, _] = grid;
    [n % nx, (n / nx) % ny, n / nx / ny]
}

/// `[i, j, k]` (0-based) of the point at file position `n`, with `k` fastest.
fn implied_index_z_fastest(n: usize, grid: [usize; 3]) -> [usize; 3] {
    let [_, ny, nz] = grid;
    [n / ny / nz, (n / nz) % ny, n % nz]
}

/// `<a> <b> <c>` tokens on a `fine FFT grid` line.
fn parse_grid_line(line: &str) -> Option<[usize; 3]> {
    let toks: Vec<&str> = line.split_whitespace().collect();
    Some([
        parse_usize(toks.first()?)?,
        parse_usize(toks.get(1)?)?,
        parse_usize(toks.get(2)?)?,
    ])
}

/// `<x> <y> <z>  a = <len>  alpha = <angle>` lattice row.
fn parse_lattice_row(row: &str) -> Option<(ThreeVector, [f64; 2])> {
    let toks: Vec<&str> = row.split_whitespace().collect();
    let vectors = floats_n::<3>(row)?;
    let length = parse_f64(toks.get(5)?)?;
    let angle = parse_f64(toks.get(8)?)?;
    Some((vectors, [length, angle]))
}

/// Read the three lattice rows that follow `Real Lattice`.
fn read_lattice<R: BufRead>(
    r: &mut LineReader<R>,
) -> Result<(Option<ThreeByThreeMatrix>, Option<SixVector>), ParseError> {
    let mut cell = [[0.0; 3]; 3];
    let mut angles = [[0.0; 2]; 3];
    for (cell_row, angle) in cell.iter_mut().zip(angles.iter_mut()) {
        let Some(row) = r.next_line()? else {
            return Err(r.eof_error("truncated lattice block in grid header"));
        };
        let Some((vectors, pair)) = parse_lattice_row(row) else {
            r.warn("malformed lattice row in grid header");
            return Ok((None, None));
        };
        *cell_row = vectors;
        *angle = pair;
    }
    let [[a, alpha], [b, beta], [c, gamma]] = angles;
    Ok((Some(cell), Some([a, b, c, alpha, beta, gamma])))
}

/// Read the header block up to and including `END header`.
///
/// Returns the header, the FFT grid and the value column names.
fn read_header<R: BufRead>(
    r: &mut LineReader<R>,
) -> Result<(GridHeader, [usize; 3], Vec<String>), ParseError> {
    let mut nspins = None;
    let mut grid = None;
    let mut unit_cell = None;
    let mut lattice_parameters = None;
    let description = loop {
        let Some(line) = r.next_line()? else {
            return Err(r.eof_error("missing 'END header' line in grid file"));
        };
        if line.trim_start().starts_with("END header") {
            break line.split('"').nth(1).map(str::to_owned);
        }
        if line.contains("Real Lattice") {
            (unit_cell, lattice_parameters) = read_lattice(r)?;
        } else if line.contains("nspins") {
            nspins = line.split_whitespace().next().and_then(parse_usize);
        } else if line.contains("fine FFT grid") {
            grid = parse_grid_line(line);
        }
    };

    let nspins = nspins.ok_or_else(|| r.syntax_error("missing 'nspins' in grid header"))?;
    let grid = grid.ok_or_else(|| r.syntax_error("missing 'fine FFT grid' in grid header"))?;
    if grid.contains(&0) {
        return Err(r.syntax_error("grid dimensions must be positive"));
    }
    let description = description
        .ok_or_else(|| r.syntax_error("missing quoted data description on 'END header' line"))?;
    let names: Vec<String> = description
        .split_whitespace()
        .skip(3)
        .map(str::to_owned)
        .collect();
    if names.is_empty() {
        return Err(r.syntax_error("no value columns named in 'END header' line"));
    }
    let header = GridHeader {
        nspins,
        unit_cell,
        lattice_parameters,
        data_description: description,
    };
    Ok((header, grid, names))
}

/// Parse one data row into its index triple and values; `Err` carries the reason.
fn parse_row(line: &str, ncols: usize) -> Result<([usize; 3], Vec<f64>), String> {
    let toks: Vec<&str> = line.split_whitespace().collect();
    if toks.len() != ncols + 3 {
        return Err(format!(
            "expected {} fields, found {}",
            ncols + 3,
            toks.len()
        ));
    }
    let mut idx = [0usize; 3];
    for (slot, tok) in idx.iter_mut().zip(&toks) {
        *slot = parse_usize(tok).ok_or_else(|| format!("malformed grid index '{tok}'"))?;
    }
    let mut values = Vec::with_capacity(ncols);
    for tok in toks.iter().skip(3) {
        if is_overflow(tok) {
            return Err("overflow ('*') in grid value".to_owned());
        }
        values.push(parse_f64(tok).ok_or_else(|| format!("malformed grid value '{tok}'"))?);
    }
    Ok((idx, values))
}

fn parse_grid_reader<R: BufRead>(
    reader: R,
    options: &ParseOptions,
    kind: GridKind,
) -> Result<ParseOutput<GridData>, ParseError> {
    let mut r = LineReader::new(reader);
    let (header, grid, names) = read_header(&mut r)?;
    let mut columns: Vec<GridColumn> = names
        .into_iter()
        .map(|name| GridColumn {
            name,
            values: Vec::new(),
        })
        .collect();
    let ncols = columns.len();
    let mut npoints: usize = 0;
    let mut z_fastest = false;

    while let Some(line) = r.next_line()? {
        if line.trim().is_empty() {
            continue;
        }
        let (idx, values) = match parse_row(line, ncols) {
            Ok(row) => row,
            Err(reason) => {
                r.warn(format!(
                    "{reason}: grid data truncated after {npoints} points"
                ));
                break;
            }
        };
        if npoints == 1 && grid[2] > 1 && idx == [1, 1, 2] {
            z_fastest = true;
        }
        let expected = if z_fastest {
            implied_index_z_fastest(npoints, grid)
        } else {
            implied_index(npoints, grid)
        }
        .map(|v| v.saturating_add(1));
        if idx != expected {
            r.warn(format!(
                "grid index {idx:?} out of order, expected {expected:?}; values kept in file order"
            ));
        }
        for (col, v) in columns.iter_mut().zip(values) {
            col.values.push(v);
        }
        npoints = npoints.saturating_add(1);
    }

    let [nx, ny, nz] = grid;
    let total = nx.saturating_mul(ny).saturating_mul(nz);
    if z_fastest && npoints == total {
        for col in &mut columns {
            let mut reordered = vec![0.0; total];
            for (src, &v) in col.values.iter().enumerate() {
                let [i, j, k] = implied_index_z_fastest(src, grid);
                reordered[i + nx * (j + ny * k)] = v;
            }
            col.values = reordered;
        }
    }
    if npoints != total {
        r.info(format!(
            "found {npoints} data points for a {nx}x{ny}x{nz} grid ({total} points): data is sampled or truncated"
        ));
    }

    let data = GridData {
        kind,
        header,
        grid,
        columns,
    };
    ParseOutput::finish(data, r.take_warnings(), options)
}

/// Parse a `.den_fmt` charge density file.
pub fn parse_den_fmt_reader<R: BufRead>(
    reader: R,
    options: &ParseOptions,
) -> Result<ParseOutput<GridData>, ParseError> {
    parse_grid_reader(reader, options, GridKind::DenFmt)
}

super::text_entry_points!(
    parse_den_fmt_reader,
    parse_den_fmt_str,
    parse_den_fmt_bytes,
    GridData
);

/// Parse a `.pot_fmt` electrostatic potential file.
pub fn parse_pot_fmt_reader<R: BufRead>(
    reader: R,
    options: &ParseOptions,
) -> Result<ParseOutput<GridData>, ParseError> {
    parse_grid_reader(reader, options, GridKind::PotFmt)
}

super::text_entry_points!(
    parse_pot_fmt_reader,
    parse_pot_fmt_str,
    parse_pot_fmt_bytes,
    GridData
);

/// Parse a `.elf_fmt` electron localisation function file.
pub fn parse_elf_fmt_reader<R: BufRead>(
    reader: R,
    options: &ParseOptions,
) -> Result<ParseOutput<GridData>, ParseError> {
    parse_grid_reader(reader, options, GridKind::ElfFmt)
}

super::text_entry_points!(
    parse_elf_fmt_reader,
    parse_elf_fmt_str,
    parse_elf_fmt_bytes,
    GridData
);

/// Parse a `.chdiff_fmt` charge difference file.
pub fn parse_chdiff_fmt_reader<R: BufRead>(
    reader: R,
    options: &ParseOptions,
) -> Result<ParseOutput<GridData>, ParseError> {
    parse_grid_reader(reader, options, GridKind::ChdiffFmt)
}

super::text_entry_points!(
    parse_chdiff_fmt_reader,
    parse_chdiff_fmt_str,
    parse_chdiff_fmt_bytes,
    GridData
);
