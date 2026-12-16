import type { CastepRun, MdGeomFrame } from 'castep-outputs-wasm';
import { trajectory_from_frames } from 'matterviz/trajectory';
import type { TrajectoryFrame, TrajectoryRun } from 'matterviz/trajectory';
import type { Crystal } from 'matterviz/structure';
import {
  entriesOf,
  getKey,
  isFiniteMat3,
  isFiniteVec3,
  makeCrystal,
  mdGeomFrameToStructure,
  stripSpeciesTag,
} from './structure';
import type { RawSite } from './structure';
import { BOHR_TO_ANG, HARTREE_TO_EV, HA_PER_BOHR3_TO_GPA, HA_PER_BOHR_TO_EV_PER_ANG, mat3Det } from './units';
import type { Mat3, Vec3 } from './units';

/** Hartree temperature (E_h / k_B) in K; `.geom`/`.md` write `T` in atomic units. */
export const HARTREE_TO_KELVIN = 315775.02480407;
/** Atomic unit of time in fs. */
export const AUT_TO_FS = 0.02418884326585747;

export interface TrajectoryBundle {
  run: TrajectoryRun;
  frames: TrajectoryFrame[];
}

const maxAbs = (values: number[]) => values.reduce((m, v) => Math.max(m, Math.abs(v)), 0);

function stressMaxGpaFromHa(stress: unknown): number | undefined {
  if (!isFiniteMat3(stress)) return undefined;
  return maxAbs(stress.flat()) * HA_PER_BOHR3_TO_GPA;
}

function frameMetadata(frame: MdGeomFrame, kind: 'geom' | 'md'): Record<string, number> {
  const meta: Record<string, number> = {};
  const e = frame.energy;
  if (e?.length && Number.isFinite(e[0])) {
    meta.energy = e[0] * HARTREE_TO_EV;
    if (kind === 'geom') {
      meta.enthalpy = e[0] * HARTREE_TO_EV;
      if (Number.isFinite(e[1])) meta.hamiltonian = e[1] * HARTREE_TO_EV;
    } else {
      if (Number.isFinite(e[1])) meta.potential_energy = e[1] * HARTREE_TO_EV;
      if (Number.isFinite(e[2])) meta.kinetic_energy = e[2] * HARTREE_TO_EV;
    }
  }
  const forces = frame.ions.filter((i) => isFiniteVec3(i.force)).map((i) => Math.hypot(...(i.force as Vec3)));
  if (forces.length) meta.force_max = Math.max(...forces) * HA_PER_BOHR_TO_EV_PER_ANG;
  const smax = stressMaxGpaFromHa(frame.stress);
  if (smax !== undefined) meta.stress_max = smax;
  if (isFiniteMat3(frame.lattice_vectors)) {
    meta.volume = Math.abs(mat3Det(frame.lattice_vectors as Mat3)) * BOHR_TO_ANG ** 3;
  }
  if (typeof frame.temperature === 'number') meta.temperature = frame.temperature * HARTREE_TO_KELVIN;
  if (typeof frame.pressure === 'number') meta.pressure = frame.pressure * HA_PER_BOHR3_TO_GPA;
  if (typeof frame.time === 'number') meta.time_fs = frame.time * AUT_TO_FS;
  return meta;
}

/**
 * Wrap `.geom` / `.md` frames as a MatterViz trajectory. Frames that cannot be converted
 * (missing cell or positions, e.g. a truncated last frame) are skipped. Throws if none convert.
 *
 * Metadata per frame: energy/enthalpy (eV), force_max (eV/Å), stress_max (GPa), volume (Å³),
 * temperature (K), pressure (GPa). `geom` enthalpy = first `E` value.
 */
export function mdGeomFramesToTrajectory(frames: MdGeomFrame[], kind: 'geom' | 'md'): TrajectoryBundle {
  const out: TrajectoryFrame[] = [];
  frames.forEach((frame, idx) => {
    const structure = mdGeomFrameToStructure(frame);
    if (!structure) return;
    out.push({ structure, step: idx, metadata: frameMetadata(frame, kind) });
  });
  if (out.length === 0) throw new Error(`No ${kind} frames could be converted to structures`);
  const run = trajectory_from_frames(out, {
    provenance: { format: kind === 'geom' ? 'castep-geom' : 'castep-md' },
    metadata: { kind, source_frames: frames.length, skipped_frames: frames.length - out.length },
  });
  return { run, frames: out };
}

const FORCE_KIND_PRIORITY = ['symmetrised', 'constrained', 'non_descript'];

/** Last per-atom force block (eV/Å in `.castep`) of a step, keyed `species:index`. */
function stepForces(step: CastepRun): Map<string, Vec3> | null {
  const kinds = entriesOf<unknown[]>(step.forces);
  if (!kinds.length) return null;
  const ordered = [...kinds].sort((a, b) => {
    const ia = FORCE_KIND_PRIORITY.indexOf(a[0]);
    const ib = FORCE_KIND_PRIORITY.indexOf(b[0]);
    return (ia < 0 ? 99 : ia) - (ib < 0 ? 99 : ib);
  });
  for (const [, blocks] of ordered) {
    for (let i = (blocks?.length ?? 0) - 1; i >= 0; i--) {
      const block = blocks[i];
      if (Array.isArray(block) && block.length && typeof block[0] === 'object' && !Array.isArray(block[0])) {
        const map = new Map<string, Vec3>();
        for (const e of block as Array<{ species: string; index: number; value: Vec3 }>) {
          if (isFiniteVec3(e.value)) map.set(`${e.species}:${e.index}`, e.value);
        }
        if (map.size) return map;
      }
    }
  }
  return null;
}

function stepStressMaxGpa(step: CastepRun): number | undefined {
  for (const [, tensors] of entriesOf<number[][]>(step.stresses)) {
    const last = tensors?.[tensors.length - 1];
    if (Array.isArray(last) && last.length && last.every(Number.isFinite)) return maxAbs(last);
  }
  return undefined;
}

function stepScfEnergy(step: CastepRun): number | undefined {
  const tables = step.scf;
  const last = tables?.[tables.length - 1];
  const cycle = last?.[last.length - 1];
  return cycle && Number.isFinite(cycle.energy) ? cycle.energy : undefined;
}

function criterionValue(step: CastepRun, key: string): number | undefined {
  const tables = step.minimisation ?? [];
  for (let i = tables.length - 1; i >= 0; i--) {
    const entry = getKey<{ value?: number; tolerance?: number }>(tables[i], key);
    if (entry && typeof entry.value === 'number') return entry.value;
  }
  return undefined;
}

/**
 * Build a trajectory from the iterations of a `.castep` geometry optimisation (used when no `.geom`
 * file was provided). Cell and positions carry forward from the last step that printed them.
 * Returns null when there is no optimisation or no usable cell/positions.
 */
export function castepGeomOptToTrajectory(run: CastepRun): TrajectoryBundle | null {
  const iterations = run?.geom_opt?.iterations;
  if (!iterations?.length) return null;

  let cell: { real_lattice?: unknown } | undefined = run.initial_cell;
  let atoms: Array<{ species: string; index: number; value: unknown }> | undefined = run.initial_positions as never;
  const frames: TrajectoryFrame[] = [];

  iterations.forEach((it, idx) => {
    if (it.cell) cell = it.cell;
    if (it.positions?.length) atoms = it.positions as never;
    if (!cell || !isFiniteMat3(cell.real_lattice) || !atoms?.length) return;

    const forces = stepForces(it);
    const sites: RawSite[] = [];
    for (const a of atoms) {
      const v = a.value as Vec3 | { pos: Vec3 };
      const abc = isFiniteVec3(v) ? v : isFiniteVec3((v as { pos: Vec3 })?.pos) ? (v as { pos: Vec3 }).pos : null;
      if (!abc) return;
      const force = forces?.get(`${a.species}:${a.index}`);
      sites.push({
        species: a.species,
        abc,
        label: `${stripSpeciesTag(a.species)}${a.index}`,
        properties: force ? { force } : {},
      });
    }
    const structure: Crystal | null = makeCrystal(cell.real_lattice, sites);
    if (!structure) return;

    const meta: Record<string, number> = {};
    const enthalpy = it.enthalpy?.[it.enthalpy.length - 1];
    if (typeof enthalpy === 'number') meta.enthalpy = enthalpy;
    const energy = stepScfEnergy(it) ?? enthalpy;
    if (typeof energy === 'number') meta.energy = energy;
    const fmax = forces
      ? Math.max(...[...forces.values()].map((f) => Math.hypot(...f)))
      : criterionValue(it, 'f_max');
    if (typeof fmax === 'number' && Number.isFinite(fmax)) meta.force_max = fmax;
    const smax = stepStressMaxGpa(it) ?? criterionValue(it, 'smax');
    if (typeof smax === 'number') meta.stress_max = smax;
    meta.volume = structure.lattice.volume;
    const dr = criterionValue(it, 'dr_max');
    if (typeof dr === 'number') meta.dr_max = dr;
    const dE = criterionValue(it, 'de_ion');
    if (typeof dE === 'number') meta.de_per_ion = dE;
    frames.push({ structure, step: idx, metadata: meta });
  });

  if (!frames.length) return null;
  const traj = trajectory_from_frames(frames, {
    provenance: { format: 'castep-geom-opt' },
    metadata: { kind: 'geom', source: 'castep', n_iterations: iterations.length },
  });
  return { run: traj, frames };
}
