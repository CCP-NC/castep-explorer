import type { GridDataJs } from 'castep-outputs-wasm';
import type { ScalarGrid3D, VolumetricData } from 'matterviz/isosurface';
import type { Crystal } from 'matterviz/structure';
import { isFiniteMat3, latticeFromParams, latticeParams } from './structure';
import type { Mat3, Vec3 } from './units';

export interface ScalarGridResult {
  /** x-fastest grid, as written by CASTEP. */
  grid: ScalarGrid3D<Float64Array>;
  /** Ready to pass in `Structure`'s `volumes`. MatterViz volumes are z-fastest, so `values` is a transposed copy. */
  volume: VolumetricData;
  /** Lattice-only `Crystal` from the grid header, else the supplied fallback, else null. */
  structure: Crystal | null;
  /** Lattice in Å (rows), if known. */
  lattice: Mat3 | null;
  kind: GridDataJs['kind'];
  columnName: string;
  columnIndex: number;
  columns: string[];
  nspins: number;
  /** Fewer points than `nx*ny*nz` were present; the rest are zero-filled. */
  truncated: boolean;
  pointsRead: number;
  dataDescription: string;
}

const UNITS: Partial<Record<GridDataJs['kind'], string>> = { pot_fmt: 'eV' };

function emptyCrystal(matrix: Mat3): Crystal {
  return { sites: [], lattice: { matrix, pbc: [true, true, true], ...latticeParams(matrix) } } as Crystal;
}

/** x-fastest (Fortran) -> z-fastest (C order), the layout of MatterViz `VolumetricData`. */
export function transposeToZFastest(data: Float64Array, [nx, ny, nz]: Vec3): Float64Array {
  const out = new Float64Array(nx * ny * nz);
  const nynz = ny * nz;
  let flat = 0;
  for (let z = 0; z < nz; z++) {
    for (let y = 0; y < ny; y++) {
      const base = y * nz + z;
      for (let x = 0; x < nx; x++) out[x * nynz + base] = data[flat++];
    }
  }
  return out;
}

function dataRange(values: Float64Array, count: number) {
  let min = Infinity;
  let max = -Infinity;
  let sum = 0;
  let n = 0;
  for (let i = 0; i < count; i++) {
    const v = values[i];
    if (!Number.isFinite(v)) continue;
    if (v < min) min = v;
    if (v > max) max = v;
    sum += v;
    n++;
  }
  if (n === 0) return { min: 0, max: 0, abs_max: 0, mean: 0 };
  return { min, max, abs_max: Math.max(Math.abs(min), Math.abs(max)), mean: sum / n };
}

/**
 * Convert a parsed `.den_fmt` / `.pot_fmt` / `.elf_fmt` / `.chdiff_fmt` grid column to MatterViz data.
 * `fallbackStructure` (from a paired `.cell`/`.castep`) is used only when the header has no lattice.
 * Throws if the grid dimensions are invalid or `columnIndex` is out of range.
 */
export function gridDataToScalarGrid(
  grid: GridDataJs,
  columnIndex = 0,
  fallbackStructure?: Crystal | null,
): ScalarGridResult {
  const dims = grid.grid as Vec3;
  if (!dims.every((d) => Number.isInteger(d) && d > 0)) throw new Error(`Invalid grid dimensions: ${dims.join('x')}`);
  const column = grid.columns[columnIndex];
  if (!column) throw new Error(`Grid has no column ${columnIndex} (has ${grid.columns.length})`);

  const total = dims[0] * dims[1] * dims[2];
  const src = column.values;
  const pointsRead = Math.min(src.length, total);
  const truncated = src.length < total;
  let values: Float64Array;
  if (src.length === total) values = src;
  else {
    values = new Float64Array(total);
    values.set(src.subarray(0, pointsRead));
  }

  const unitCell = grid.header.unit_cell as unknown;
  const params = grid.header.lattice_parameters as number[] | undefined;
  const lattice: Mat3 | null = isFiniteMat3(unitCell) ? unitCell : params ? latticeFromParams(params) : null;

  const structure = fallbackStructure?.sites?.length
    ? fallbackStructure
    : lattice
      ? emptyCrystal(lattice)
      : (fallbackStructure ?? null);
  const matrix: Mat3 | null = lattice ?? (structure && 'lattice' in structure ? (structure.lattice.matrix as Mat3) : null);

  const range = dataRange(values, pointsRead);
  const scalar: ScalarGrid3D<Float64Array> = { values, dims, order: 'x_fastest' };
  const zValues = transposeToZFastest(values, dims);
  const volume = {
    values: zValues,
    id: `${grid.kind}:${column.name}`,
    order: 'z_fastest',
    dims,
    lattice: matrix ?? [
      [1, 0, 0],
      [0, 1, 0],
      [0, 0, 1],
    ],
    origin: [0, 0, 0],
    data_range: range,
    periodic: true,
    label: column.name || grid.kind,
    units: UNITS[grid.kind] ?? null,
    source_filename: undefined,
    signed: range.min < 0 && range.max > 0,
  } as unknown as VolumetricData;

  return {
    grid: scalar,
    volume,
    structure,
    lattice: matrix,
    kind: grid.kind,
    columnName: column.name,
    columnIndex,
    columns: grid.columns.map((c) => c.name),
    nspins: grid.header.nspins,
    truncated,
    pointsRead,
    dataDescription: grid.header.data_description,
  };
}

/**
 * Tile a periodic `z_fastest` `VolumetricData` into an `[sa, sb, sc]` supercell.
 * Returns the original volume unchanged when repeat is `[1, 1, 1]`.
 */
export function tileVolume(volume: VolumetricData, repeat: [number, number, number]): VolumetricData {
  const [sa, sb, sc] = repeat.map((n) => Math.max(1, Math.min(4, Math.round(n)))) as [number, number, number];
  if (sa === 1 && sb === 1 && sc === 1) return volume;
  const [nx, ny, nz] = volume.dims;
  const [tnx, tny, tnz] = [nx * sa, ny * sb, nz * sc];
  const src = volume.values;
  const out = new Float64Array(tnx * tny * tnz);
  const srcNyNz = ny * nz;
  const outNyNz = tny * tnz;
  for (let x = 0; x < tnx; x++) {
    const sxOff = (x % nx) * srcNyNz;
    const oxOff = x * outNyNz;
    for (let y = 0; y < tny; y++) {
      const syOff = sxOff + (y % ny) * nz;
      const oyOff = oxOff + y * tnz;
      for (let z = 0; z < tnz; z++) {
        out[oyOff + z] = src[syOff + (z % nz)];
      }
    }
  }
  const [a, b, c] = volume.lattice;
  return {
    ...volume,
    id: `${volume.id}:${sa}x${sb}x${sc}`,
    dims: [tnx, tny, tnz],
    lattice: [
      [a[0] * sa, a[1] * sa, a[2] * sa],
      [b[0] * sb, b[1] * sb, b[2] * sb],
      [c[0] * sc, c[1] * sc, c[2] * sc],
    ],
    values: out,
  };
}
