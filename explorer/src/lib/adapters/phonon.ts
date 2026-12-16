import type { PhononData, PhononDosData } from 'castep-outputs-wasm';
import type {
  BaseBandStructure,
  Complex,
  DosData,
  PhononBandStructure,
  PhononDos,
  PhononMode,
  PhononModeAtom,
  PhononModeData,
  PhononModeDataset,
  PhononPathSegment,
  PhononQPointModes,
  VibrationalMode,
  VibrationalSpectrum,
} from 'matterviz/spectral';
import type { Crystal } from 'matterviz/structure';
import { buildKPath } from './bands';
import type { CellKpointLabel } from './bands';
import { entriesOf, makeCrystal, stripSpeciesTag } from './structure';
import { CM1_TO_THZ } from './units';
import type { Mat3, Vec3 } from './units';

/** Frequencies below this (cm⁻¹) count as imaginary; Γ acoustic modes carry ~-0.05 cm⁻¹ of numerical noise. */
export const IMAGINARY_THRESHOLD_CM1 = -1;

export interface PhononSummary {
  nAtoms: number;
  nBranches: number;
  nQpoints: number;
  /** True if the q-points form a path; false for a grid (band plot is then only indicative). */
  isPath: boolean;
  hasEigenvectors: boolean;
  hasIr: boolean;
  hasRaman: boolean;
  hasImaginaryModes: boolean;
  minFrequencyCm1?: number;
  maxFrequencyCm1?: number;
  gammaQpointIdx: number | null;
}

export interface PhononForMatterviz {
  /** `Bands` `band_structs` entry, frequencies in THz. */
  bandStructure: PhononBandStructure | null;
  bandStructs: Record<string, BaseBandStructure>;
  /** Total DOS in THz (density per THz), from `.phonon_dos`. */
  dos: PhononDos | null;
  /** `Dos` `doses` prop (`{ 'CASTEP DOS': total }`), empty without a DOS file. */
  doses: Record<string, DosData>;
  /** Per-species projected DOS (same units as `dos`). */
  pdos: Record<string, PhononDos>;
  /** `PhononModeExplorer` `phonons.modes`. */
  modeData: PhononModeData;
  /** `PhononModeExplorer` `phonons` prop. */
  dataset: PhononModeDataset;
  /** `IrRamanSpectrum` `spectrum` prop, or null if the file has no IR/Raman columns. */
  spectrum: VibrationalSpectrum | null;
  structure: Crystal | null;
  summary: PhononSummary;
}

const toThz = (cm1: number) => cm1 * CM1_TO_THZ;

function buildAtoms(phonon: PhononData): PhononModeAtom[] {
  const c = phonon.coords;
  const n = phonon.ions ?? c?.spec?.length ?? 0;
  return Array.from({ length: n }, (_, i) => ({
    symbol: stripSpeciesTag(c.spec[i] ?? ''),
    mass: c.mass[i] ?? 0,
    coordinates: [c.u[i] ?? 0, c.v[i] ?? 0, c.w[i] ?? 0] as Vec3,
  }));
}

/** CASTEP lists eigenvectors as `branches x ions` rows of complex xyz. */
function eigenvectorForMode(
  eigenvectors: Array<Array<{ re: number; im: number }>> | undefined,
  mode: number,
  nAtoms: number,
  nBranches: number,
): Complex[][] | null {
  if (!eigenvectors || eigenvectors.length !== nBranches * nAtoms) return null;
  const out: Complex[][] = [];
  for (let a = 0; a < nAtoms; a++) {
    const row = eigenvectors[mode * nAtoms + a];
    if (!row || row.length !== 3) return null;
    out.push(row.map((z) => [z.re, z.im] as Complex));
  }
  return out;
}

function pickIrRamanQpoint(qpts: NonNullable<PhononData['qpts']>, gamma: number | null): number {
  const hasData = (i: number) => (qpts[i].ir_intensity?.length ?? 0) > 0 || (qpts[i].raman_intensity?.length ?? 0) > 0;
  if (gamma !== null && hasData(gamma)) return gamma;
  return qpts.findIndex((_, i) => hasData(i));
}

/** Values listed only for the filled modes; align to the highest-frequency modes when fewer than branches. */
function alignColumn(values: number[] | undefined, nBranches: number): Array<number | null> {
  const out: Array<number | null> = new Array(nBranches).fill(null);
  if (!values?.length) return out;
  const offset = Math.max(0, nBranches - values.length);
  values.forEach((v, i) => {
    if (offset + i < nBranches) out[offset + i] = v;
  });
  return out;
}

function buildSpectrum(
  qpts: NonNullable<PhononData['qpts']>,
  qIdx: number,
  nAtoms: number,
  nBranches: number,
  isGamma: boolean,
): VibrationalSpectrum | null {
  if (qIdx < 0) return null;
  const q = qpts[qIdx];
  const freqs = q.eigenvalues ?? [];
  const ir = alignColumn(q.ir_intensity, nBranches);
  const raman = alignColumn(q.raman_intensity, nBranches);
  const hasRaman = (q.raman_intensity?.length ?? 0) > 0;
  const modes: VibrationalMode[] = freqs.map((f, i) => ({
    mode_idx: i,
    frequency: toThz(f),
    ir_intensity: ir[i] ?? 0,
    raman_activity: hasRaman ? (raman[i] ?? 0) : null,
    depolarization_ratio: null,
    is_acoustic: isGamma && i < 3,
    is_imaginary: f < IMAGINARY_THRESHOLD_CM1,
  }));
  return { modes, n_atoms: nAtoms, q_position: q.qpt as Vec3, has_raman: hasRaman };
}

function convertDos(dosFile: PhononDosData): { dos: PhononDos | null; pdos: Record<string, PhononDos> } {
  const block = dosFile.dos?.[0];
  if (!block?.freq?.length) return { dos: null, pdos: {} };
  const frequencies = block.freq.map(toThz);
  // g(ν)dν is invariant: density per cm⁻¹ -> per THz divides by the cm⁻¹→THz factor.
  const perThz = (g: number[]) => g.map((x) => x / CM1_TO_THZ);
  const pdos: Record<string, PhononDos> = {};
  for (const [name, g] of entriesOf<number[]>(block.species)) {
    pdos[stripSpeciesTag(name)] = { type: 'phonon', frequencies, densities: perThz(g) };
  }
  return { dos: { type: 'phonon', frequencies, densities: perThz(block.g) }, pdos };
}

/**
 * Convert `.phonon` (+ optional `.phonon_dos`) into the inputs of MatterViz's `Bands`, `Dos`,
 * `PhononModeExplorer` and `IrRamanSpectrum`. All frequencies are converted from cm⁻¹ to THz, the
 * unit those components expect for phonon data (they convert for display).
 *
 * Q-points are taken as fractional reciprocal coordinates. IR/Raman columns shorter than the
 * number of branches are right-aligned (blank leading modes). `cellLabels` name the q-points from the
 * `.cell` file's `phonon_kpoint_path` comments.
 */
export function phononDataToMatterviz(
  phonon: PhononData,
  dos?: PhononDosData,
  cellLabels?: CellKpointLabel[],
): PhononForMatterviz {
  const qpts = (phonon.qpts ?? []).filter((q) => q.eigenvalues && q.eigenvalues.length > 0);
  const atoms = buildAtoms(phonon);
  const nAtoms = atoms.length;
  const nBranches = phonon.branches ?? nAtoms * 3;
  const lattice = (phonon.unit_cell as Mat3 | undefined) ?? null;

  const path = buildKPath(
    qpts.map((q) => q.qpt as Vec3),
    lattice,
    cellLabels,
  );

  const qModes: PhononQPointModes[] = qpts.map((q, i) => ({
    q_position: q.qpt as Vec3,
    distance: path.distance[i],
    modes: (q.eigenvalues as number[]).map(
      (f, m): PhononMode => ({
        frequency: toThz(f),
        eigenvector: eigenvectorForMode(q.eigenvectors as never, m, nAtoms, nBranches),
      }),
    ),
  }));

  const pathSegments: PhononPathSegment[] = path.branches.map((b) => ({
    start_index: b.start_index,
    end_index: b.end_index,
    start_label: path.qpoints[b.start_index]?.label ?? null,
    end_label: path.qpoints[b.end_index]?.label ?? null,
  }));

  const modeData: PhononModeData = {
    n_atoms: nAtoms,
    atoms,
    lattice,
    qpoints: qModes,
    path_segments: qpts.length ? pathSegments : [],
  };

  const gammaIdx = qpts.findIndex((q) => (q.qpt as Vec3).every((x) => Math.abs(x) < 1e-6));
  const gamma = gammaIdx >= 0 ? gammaIdx : null;
  const irIdx = pickIrRamanQpoint(qpts, gamma);
  const spectrum = buildSpectrum(qpts, irIdx, nAtoms, nBranches, irIdx >= 0 && irIdx === gamma);

  const nModes = qModes[0]?.modes.length ?? 0;
  const bands = Array.from({ length: nModes }, (_, m) => qModes.map((q) => q.modes[m]?.frequency ?? NaN));
  const allCm1 = qpts.flatMap((q) => q.eigenvalues as number[]);
  const hasImaginary = allCm1.some((f) => f < IMAGINARY_THRESHOLD_CM1);

  const bandStructure: PhononBandStructure | null = qpts.length
    ? {
        type: 'phonon',
        qpoints: path.qpoints,
        recip_lattice: path.recip_lattice,
        branches: path.branches,
        labels_dict: path.labels_dict,
        distance: path.distance,
        nb_bands: nModes,
        bands,
        has_imaginary_modes: hasImaginary,
      }
    : null;

  const { dos: totalDos, pdos } = dos ? convertDos(dos) : { dos: null, pdos: {} };
  const doses: Record<string, DosData> = totalDos ? { 'CASTEP DOS': totalDos } : {};

  const structure =
    lattice && nAtoms
      ? makeCrystal(
          lattice,
          atoms.map((a, i) => ({ species: a.symbol, abc: a.coordinates, label: `${a.symbol}${i + 1}` })),
        )
      : null;

  return {
    bandStructure,
    bandStructs: bandStructure ? { CASTEP: bandStructure } : {},
    dos: totalDos,
    doses,
    pdos,
    modeData,
    dataset: { modes: modeData, ...(spectrum ? { spectrum } : {}) },
    spectrum,
    structure,
    summary: {
      nAtoms,
      nBranches,
      nQpoints: qpts.length,
      isPath: !path.isMesh,
      hasEigenvectors: qModes.some((q) => q.modes.some((m) => m.eigenvector !== null)),
      hasIr: qpts.some((q) => (q.ir_intensity?.length ?? 0) > 0),
      hasRaman: qpts.some((q) => (q.raman_intensity?.length ?? 0) > 0),
      hasImaginaryModes: hasImaginary,
      minFrequencyCm1: allCm1.length ? allCm1.reduce((m, x) => Math.min(m, x), Infinity) : undefined,
      maxFrequencyCm1: allCm1.length ? allCm1.reduce((m, x) => Math.max(m, x), -Infinity) : undefined,
      gammaQpointIdx: gamma,
    },
  };
}

export type SupercellSuggestion =
  | { kind: 'ok'; supercell: Vec3; atoms: number }
  | { kind: 'too_large'; supercell: Vec3; atoms: number }
  | { kind: 'incommensurate' };

/**
 * Smallest diagonal supercell `[na, nb, nc]` in which a phonon mode at fractional `q` is periodic
 * (`n_i * q_i` is an integer within `tol`), capped at `maxAxis` / `maxCells` / `maxAtoms` so the
 * 3D viewer stays responsive.
 */
export function suggestCommensurateSupercell(
  q: Vec3,
  nAtoms: number,
  { maxSearch = 12, maxAxis = 6, maxCells = 36, maxAtoms = 240, tol = 1e-3 } = {},
): SupercellSuggestion {
  const mults: number[] = [];
  for (const qi of q) {
    let found = 0;
    for (let n = 1; n <= maxSearch; n++) {
      if (Math.abs(n * qi - Math.round(n * qi)) < tol) {
        found = n;
        break;
      }
    }
    if (found === 0) return { kind: 'incommensurate' };
    mults.push(found);
  }
  const supercell = mults as Vec3;
  const cells = supercell[0] * supercell[1] * supercell[2];
  const atoms = cells * Math.max(1, nAtoms);
  const reasonable =
    Math.max(...supercell) <= maxAxis && cells <= maxCells && atoms <= maxAtoms;
  return { kind: reasonable ? 'ok' : 'too_large', supercell, atoms };
}
