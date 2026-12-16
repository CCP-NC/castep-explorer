import type { CastepRun, ErrData, MdGeomFrame, ScfCycle } from 'castep-outputs-wasm';
import { cartToFrac, entriesOf, fracToCart, getKey, isFiniteMat3, isFiniteVec3, mat3Inverse, stripSpeciesTag } from '../adapters/structure';
import { BOHR_TO_ANG, HARTREE_TO_EV, HA_PER_BOHR3_TO_GPA, HA_PER_BOHR_TO_EV_PER_ANG, mat3Det } from '../adapters/units';
import type { Mat3, Vec3 } from '../adapters/units';

export interface GeomStepMetrics {
  /** 0 is the initial configuration. */
  step: number;
  energyEv?: number;
  enthalpyEv?: number;
  /** Signed change of enthalpy (else energy) since the previous step, per ion. Negative is downhill. */
  dEPerIonEv?: number;
  fMaxEvAng?: number;
  fRmsEvAng?: number;
  dRMaxAng?: number;
  sMaxGpa?: number;
  volumeAng3?: number;
  /** 0-based position in the ion list. */
  maxForceAtomIdx?: number;
  maxForceSpecies?: string;
  convergedFlags?: { energy?: boolean; force?: boolean; disp?: boolean; stress?: boolean };
  scfCycles?: ScfCycle[];
  scfCount?: number;
  scfConverged?: boolean;
  trialLambdas?: number[];
  /** Density residual shows charge sloshing in this step's SCF. */
  scfOscillating?: boolean;
}

export interface GeomTolerances {
  energyEvPerIon: number;
  forceEvAng: number;
  dispAng: number;
  stressGpa: number;
  /** `castep` when at least one value was read from the output, else the CASTEP defaults. */
  source: 'castep' | 'default';
}

export type DiagnosticSeverity = 'error' | 'warning' | 'info' | 'success';

export interface DiagnosticIssue {
  id: string;
  severity: DiagnosticSeverity;
  title: string;
  summary: string;
  suggestion?: string;
  steps?: number[];
}

export interface GeomOptAnalysis {
  steps: GeomStepMetrics[];
  tolerances: GeomTolerances;
  converged: boolean;
  minimiser?: string;
  nAtoms: number;
  issues: DiagnosticIssue[];
  summary: {
    /** Optimisation steps taken, excluding the initial configuration (`steps.length - 1`). */
    totalSteps: number;
    initialEnergyEv?: number;
    finalEnergyEv?: number;
    deltaEnergyEv?: number;
    finalFMaxEvAng?: number;
    finalSMaxGpa?: number;
    volumeChangePct?: number;
  };
}

export interface GeomOptInput {
  geomFrames?: MdGeomFrame[];
  castepRuns?: CastepRun[];
  errData?: ErrData;
  parseWarnings?: Array<{ line?: number; message: string }>;
}

export const DEFAULT_GEOM_TOLERANCES: GeomTolerances = {
  energyEvPerIon: 1e-5,
  forceEvAng: 0.05,
  dispAng: 1e-3,
  stressGpa: 0.1,
  source: 'default',
};

const SCF_HIGH_CYCLES = 40;
const VOLUME_CHANGE_WARN_PCT = 25;
const VOLUME_COLLAPSE_RATIO = 0.5;
const DISP_SPIKE_ANG = 0.5;
const RESIDUAL_STRESS_FACTOR = 5;

const finite = (x: unknown): x is number => typeof x === 'number' && Number.isFinite(x);
const maxAbs = (xs: number[]) => xs.reduce((m, x) => Math.max(m, Math.abs(x)), 0);
const last = <T>(xs: readonly T[] | undefined): T | undefined => (xs && xs.length ? xs[xs.length - 1] : undefined);

function fmt(x: number | undefined, unit = ''): string {
  if (x === undefined || !Number.isFinite(x)) return 'n/a';
  const abs = Math.abs(x);
  const s = abs !== 0 && (abs < 1e-2 || abs >= 1e4) ? x.toExponential(2) : x.toPrecision(3);
  return unit ? `${s} ${unit}` : s;
}

function stepList(steps: number[], max = 8): string {
  if (steps.length <= max) return steps.join(', ');
  return `${steps.slice(0, max).join(', ')}, … (${steps.length} total)`;
}

// ---------------------------------------------------------------------------
// Option lookup (`.castep` header "options" groups)
// ---------------------------------------------------------------------------

function findOption(runs: CastepRun[], pattern: RegExp): unknown {
  for (let r = runs.length - 1; r >= 0; r--) {
    for (const [, group] of entriesOf(runs[r]?.options)) {
      for (const [key, value] of entriesOf(group)) {
        if (pattern.test(key)) return value;
      }
    }
  }
  return undefined;
}

function optionNumber(value: unknown): number | undefined {
  if (finite(value)) return value;
  if (Array.isArray(value) && finite(value[0])) return value[0];
  if (typeof value === 'string') {
    const n = parseFloat(value);
    return Number.isFinite(n) ? n : undefined;
  }
  return undefined;
}

// ---------------------------------------------------------------------------
// Step extraction from .geom frames
// ---------------------------------------------------------------------------

interface FrameDerived {
  steps: GeomStepMetrics[];
  nAtoms: number;
  speciesByIdx: string[];
}

function framesToSteps(frames: MdGeomFrame[]): FrameDerived {
  const steps: GeomStepMetrics[] = [];
  const nAtoms = frames[0]?.ions?.length ?? 0;
  const speciesByIdx = (frames[0]?.ions ?? []).map((i) => stripSpeciesTag(i.species));
  let prev: MdGeomFrame | undefined;
  frames.forEach((frame, step) => {
    const m: GeomStepMetrics = { step };
    const e = frame.energy?.[0];
    if (finite(e)) {
      m.energyEv = e * HARTREE_TO_EV;
      m.enthalpyEv = e * HARTREE_TO_EV;
    }
    let best = -1;
    let sumSq = 0;
    let n = 0;
    let fMax = 0;
    frame.ions?.forEach((ion, idx) => {
      if (!isFiniteVec3(ion.force)) return;
      const f = Math.hypot(...ion.force) * HA_PER_BOHR_TO_EV_PER_ANG;
      sumSq += f * f;
      n++;
      if (f >= fMax) {
        fMax = f;
        best = idx;
      }
    });
    if (n) {
      m.fMaxEvAng = fMax;
      m.fRmsEvAng = Math.sqrt(sumSq / n);
      m.maxForceAtomIdx = best;
      m.maxForceSpecies = speciesByIdx[best] ?? stripSpeciesTag(frame.ions[best].species);
    }
    if (isFiniteMat3(frame.stress)) m.sMaxGpa = maxAbs((frame.stress as number[][]).flat()) * HA_PER_BOHR3_TO_GPA;
    if (isFiniteMat3(frame.lattice_vectors)) {
      m.volumeAng3 = Math.abs(mat3Det(frame.lattice_vectors as Mat3)) * BOHR_TO_ANG ** 3;
    }
    if (Array.isArray(frame.converged) && frame.converged.length > 0) {
      m.convergedFlags = {
        energy: frame.converged[0],
        force: frame.converged[1],
        disp: frame.converged[2],
        stress: frame.converged[3],
      };
    }
    if (prev) {
      const prevE = steps[step - 1]?.enthalpyEv;
      if (finite(m.enthalpyEv) && finite(prevE) && nAtoms) m.dEPerIonEv = (m.enthalpyEv - prevE) / nAtoms;
      m.dRMaxAng = maxDisplacementAng(prev, frame);
    }
    steps.push(m);
    prev = frame;
  });
  return { steps, nAtoms, speciesByIdx };
}

/** Largest ion displacement between frames in Å, using the minimum image in the current cell. */
function maxDisplacementAng(a: MdGeomFrame, b: MdGeomFrame): number | undefined {
  if (!a.ions || !b.ions || a.ions.length !== b.ions.length) return undefined;
  const cell = b.lattice_vectors as unknown;
  const inv = isFiniteMat3(cell) ? mat3Inverse(cell as Mat3) : null;
  let max = 0;
  let any = false;
  for (let i = 0; i < b.ions.length; i++) {
    const p = a.ions[i].position;
    const q = b.ions[i].position;
    if (!isFiniteVec3(p) || !isFiniteVec3(q)) continue;
    let d: Vec3 = [q[0] - p[0], q[1] - p[1], q[2] - p[2]];
    if (inv) {
      const f = cartToFrac(d, inv).map((x) => x - Math.round(x)) as Vec3;
      d = fracToCart(f, cell as Mat3);
    }
    max = Math.max(max, Math.hypot(...d) * BOHR_TO_ANG);
    any = true;
  }
  return any ? max : undefined;
}

// ---------------------------------------------------------------------------
// Step extraction from .castep geometry optimisation iterations
// ---------------------------------------------------------------------------

interface CriterionRow {
  value: number;
  tolerance: number;
  converged: boolean;
}

interface CastepStepInfo {
  metrics: GeomStepMetrics;
  criteria: { energy?: CriterionRow; force?: CriterionRow; disp?: CriterionRow; stress?: CriterionRow };
  warnings: string[];
  unsatisfiedConstraints: Array<{ type: string; current: number; target?: number }>;
  hasConstraints: boolean;
}

const FORCE_KIND_PRIORITY = ['symmetrised', 'constrained', 'non_descript'];

function isCriterion(e: unknown): e is CriterionRow {
  return !!e && typeof e === 'object' && 'converged' in e && 'tolerance' in e && 'value' in e;
}

function lastCriteriaTable(it: CastepRun): CastepStepInfo['criteria'] {
  const tables = it.minimisation ?? [];
  for (let i = tables.length - 1; i >= 0; i--) {
    const t = tables[i];
    const de = getKey(t, 'de_ion');
    const f = getKey(t, 'f_max');
    const dr = getKey(t, 'dr_max');
    const s = getKey(t, 'smax');
    if ([de, f, dr, s].some(isCriterion)) {
      return {
        energy: isCriterion(de) ? de : undefined,
        force: isCriterion(f) ? f : undefined,
        disp: isCriterion(dr) ? dr : undefined,
        stress: isCriterion(s) ? s : undefined,
      };
    }
  }
  return {};
}

function trialLambdasOf(it: CastepRun): number[] | undefined {
  const direct = it.geom_opt?.trial;
  if (direct?.length) return direct.filter(finite);
  const out: number[] = [];
  for (const t of it.minimisation ?? []) {
    for (const [key, entry] of entriesOf<{ lambda?: number }>(t)) {
      if (/trial/i.test(key) && entry && finite(entry.lambda)) out.push(entry.lambda);
    }
  }
  return out.length ? out : undefined;
}

function forcesOf(it: CastepRun): Array<{ species: string; vec: Vec3 }> | null {
  const kinds = entriesOf<unknown[]>(it.forces).sort((a, b) => {
    const ia = FORCE_KIND_PRIORITY.indexOf(a[0]);
    const ib = FORCE_KIND_PRIORITY.indexOf(b[0]);
    return (ia < 0 ? 99 : ia) - (ib < 0 ? 99 : ib);
  });
  for (const [, blocks] of kinds) {
    for (let i = (blocks?.length ?? 0) - 1; i >= 0; i--) {
      const block = blocks[i];
      if (Array.isArray(block) && block.length && !Array.isArray(block[0])) {
        const atoms = (block as Array<{ species: string; value: Vec3 }>).filter((a) => isFiniteVec3(a.value));
        if (atoms.length) return atoms.map((a) => ({ species: stripSpeciesTag(a.species), vec: a.value }));
      }
    }
  }
  return null;
}

function scfOscillation(residuals: number[]): boolean {
  const r = residuals.filter((x) => finite(x) && x > 0);
  if (r.length < 8) return false;
  const logs = r.map((x) => Math.log10(x));
  let reversals = 0;
  let prevSign = 0;
  for (let i = 1; i < logs.length; i++) {
    const d = logs[i] - logs[i - 1];
    if (Math.abs(d) < 0.05) continue;
    const sign = Math.sign(d);
    if (prevSign !== 0 && sign !== prevSign) reversals++;
    prevSign = sign;
  }
  const drop = r[r.length - 1] / r[0];
  return reversals >= 4 && drop > 0.01;
}

function castepStep(it: CastepRun, step: number, maxScf: number | undefined, scfTol: number | undefined): CastepStepInfo {
  const m: GeomStepMetrics = { step };
  const enthalpy = last(it.enthalpy);
  if (finite(enthalpy)) m.enthalpyEv = enthalpy;

  const scfTable = last(it.scf);
  if (scfTable?.length) {
    m.scfCycles = scfTable;
    const counted = scfTable.filter((c) => c.energy_gain !== undefined && c.energy_gain !== null);
    m.scfCount = counted.length;
    const lastCycle = last(scfTable);
    if (lastCycle && finite(lastCycle.energy)) m.energyEv = lastCycle.energy;
    m.scfOscillating = scfOscillation(scfTable.map((c) => c.density_residual as number));
  }
  if (m.energyEv === undefined && m.enthalpyEv !== undefined) m.energyEv = m.enthalpyEv;

  const warnings = (it.warning ?? []).filter((w) => typeof w === 'string');
  if (m.scfCount !== undefined) {
    const lastGain = last(m.scfCycles)?.energy_gain;
    const warned = warnings.some((w) => /not reached the groundstate|not converge|failed to converge/i.test(w));
    const atCap = maxScf !== undefined && m.scfCount >= maxScf;
    const aboveTol = finite(scfTol) && finite(lastGain) && Math.abs(lastGain) > scfTol;
    m.scfConverged = !(warned || atCap || aboveTol);
  }

  const lambdas = trialLambdasOf(it);
  if (lambdas) m.trialLambdas = lambdas;

  const forces = forcesOf(it);
  if (forces) {
    let best = 0;
    let sumSq = 0;
    forces.forEach((f, i) => {
      const n = Math.hypot(...f.vec);
      sumSq += n * n;
      if (n > Math.hypot(...forces[best].vec)) best = i;
    });
    m.fMaxEvAng = Math.hypot(...forces[best].vec);
    m.fRmsEvAng = Math.sqrt(sumSq / forces.length);
    m.maxForceAtomIdx = best;
    m.maxForceSpecies = forces[best].species;
  }
  for (const [, tensors] of entriesOf<number[][]>(it.stresses)) {
    const t = last(tensors);
    if (Array.isArray(t) && t.length && t.every(finite)) {
      m.sMaxGpa = maxAbs(t);
      break;
    }
  }
  if (finite(it.cell?.volume)) m.volumeAng3 = it.cell?.volume;

  const criteria = lastCriteriaTable(it);
  if (criteria.force && m.fMaxEvAng === undefined && criteria.force.value > 0) m.fMaxEvAng = criteria.force.value;
  if (criteria.stress && m.sMaxGpa === undefined) m.sMaxGpa = criteria.stress.value;
  if (criteria.disp) m.dRMaxAng = criteria.disp.value;
  if (criteria.energy || criteria.force || criteria.disp || criteria.stress) {
    m.convergedFlags = {
      energy: criteria.energy?.converged,
      force: criteria.force?.converged,
      disp: criteria.disp?.converged,
      stress: criteria.stress?.converged,
    };
  }

  const constraints = it.internal_constraints ?? [];
  const unsatisfied = constraints
    .filter((c) => c && c.satisfied === false)
    .map((c) => ({ type: String(c.type), current: c.current, target: c.target ?? undefined }));

  return { metrics: m, criteria, warnings, unsatisfiedConstraints: unsatisfied, hasConstraints: constraints.length > 0 };
}

interface CastepDerived {
  infos: CastepStepInfo[];
  nAtoms: number;
  finalConfigPresent: boolean;
  minimiser?: string;
  maxIter?: number;
  maxScf?: number;
  options: {
    energy?: number;
    force?: number;
    disp?: number;
    stress?: number;
  };
  runLevelConstraints: Array<{ type: string; current: number; target?: number }>;
}

function castepDerive(runs: CastepRun[]): CastepDerived {
  const optRuns = runs.filter((r) => r?.geom_opt?.iterations?.length);
  const maxScf = optionNumber(findOption(runs, /max\.? number of SCF cycles/i));
  const scfTol = optionNumber(findOption(runs, /^total energy \/ atom convergence tol/i));
  const minimiserRaw = findOption(runs, /optimi[sz]ation method/i);
  const infos: CastepStepInfo[] = [];
  let nAtoms = 0;
  let finalConfigPresent = false;
  const runLevelConstraints: CastepDerived['runLevelConstraints'] = [];
  for (const run of optRuns) {
    const iterations = run.geom_opt?.iterations ?? [];
    iterations.forEach((it) => infos.push(castepStep(it, infos.length, maxScf, scfTol)));
    if (run.geom_opt?.final_configuration) finalConfigPresent = true;
    nAtoms = Math.max(nAtoms, run.initial_positions?.length ?? 0, run.geom_opt?.final_configuration?.atoms?.length ?? 0);
    for (const c of run.internal_constraints ?? []) {
      if (c && c.satisfied === false) runLevelConstraints.push({ type: String(c.type), current: c.current, target: c.target ?? undefined });
    }
  }
  if (!nAtoms) {
    for (const run of optRuns) {
      for (const it of run.geom_opt?.iterations ?? []) {
        nAtoms = forcesOf(it)?.length ?? 0;
        if (nAtoms) break;
      }
      if (nAtoms) break;
    }
  }
  return {
    infos,
    nAtoms,
    finalConfigPresent,
    minimiser: typeof minimiserRaw === 'string' ? minimiserRaw.trim() : undefined,
    maxIter: optionNumber(findOption(runs, /max(imum|\.)? number of steps/i)),
    maxScf,
    options: {
      energy: optionNumber(findOption(runs, /^total energy convergence tol/i)),
      force: optionNumber(findOption(runs, /max ionic \|?force/i)),
      disp: optionNumber(findOption(runs, /max ionic \|?displacement/i)),
      stress: optionNumber(findOption(runs, /max \|?stress component/i)),
    },
    runLevelConstraints,
  };
}

// ---------------------------------------------------------------------------
// Merge, tolerances, convergence flags
// ---------------------------------------------------------------------------

function resolveTolerances(derived: CastepDerived): GeomTolerances {
  const d = DEFAULT_GEOM_TOLERANCES;
  const fromTable = (key: keyof CastepStepInfo['criteria']) => {
    for (let i = derived.infos.length - 1; i >= 0; i--) {
      const c = derived.infos[i].criteria[key];
      if (c && finite(c.tolerance) && c.tolerance > 0) return c.tolerance;
    }
    return undefined;
  };
  const energy = fromTable('energy') ?? derived.options.energy;
  const force = fromTable('force') ?? derived.options.force;
  const disp = fromTable('disp') ?? derived.options.disp;
  const stress = fromTable('stress') ?? derived.options.stress;
  const any = [energy, force, disp, stress].some(finite);
  return {
    energyEvPerIon: energy ?? d.energyEvPerIon,
    forceEvAng: force ?? d.forceEvAng,
    dispAng: disp ?? d.dispAng,
    stressGpa: stress ?? d.stressGpa,
    source: any ? 'castep' : 'default',
  };
}

function mergeSteps(base: GeomStepMetrics[], infos: CastepStepInfo[], nAtoms: number): GeomStepMetrics[] {
  if (!base.length) {
    return infos.map((info, i) => {
      const m = { ...info.metrics };
      const prev = infos[i - 1]?.metrics;
      const cur = m.enthalpyEv ?? m.energyEv;
      const before = prev ? (prev.enthalpyEv ?? prev.energyEv) : undefined;
      if (i > 0 && finite(cur) && finite(before) && nAtoms) m.dEPerIonEv = (cur - before) / nAtoms;
      else if (i > 0) {
        const row = info.criteria.energy;
        if (row && finite(row.value)) m.dEPerIonEv = row.value;
      }
      return m;
    });
  }
  return base.map((m, i) => {
    const info = infos[i];
    if (!info) return m;
    const c = info.metrics;
    const tableDE = i > 0 && info.criteria.energy && finite(info.criteria.energy.value) ? info.criteria.energy.value : undefined;
    return {
      ...c,
      ...m,
      scfCycles: c.scfCycles,
      scfCount: c.scfCount,
      scfConverged: c.scfConverged,
      scfOscillating: c.scfOscillating,
      trialLambdas: c.trialLambdas,
      convergedFlags: c.convergedFlags,
      sMaxGpa: m.sMaxGpa ?? c.sMaxGpa,
      volumeAng3: m.volumeAng3 ?? c.volumeAng3,
      dEPerIonEv: m.dEPerIonEv ?? tableDE,
    };
  });
}

function relativeSpread(values: number[]): number {
  const mean = values.reduce((s, x) => s + x, 0) / values.length;
  return mean === 0 ? 0 : (Math.max(...values) - Math.min(...values)) / Math.abs(mean);
}

function fillFlags(steps: GeomStepMetrics[], tol: GeomTolerances, stressActive: boolean) {
  for (const s of steps) {
    const flags = s.convergedFlags ?? {};
    const computed = {
      energy: finite(s.dEPerIonEv) ? Math.abs(s.dEPerIonEv) <= tol.energyEvPerIon : undefined,
      force: finite(s.fMaxEvAng) ? s.fMaxEvAng <= tol.forceEvAng : undefined,
      disp: finite(s.dRMaxAng) ? s.dRMaxAng <= tol.dispAng : undefined,
      stress: stressActive && finite(s.sMaxGpa) ? s.sMaxGpa <= tol.stressGpa : undefined,
    };
    s.convergedFlags = {
      energy: flags.energy ?? computed.energy,
      force: flags.force ?? computed.force,
      disp: flags.disp ?? computed.disp,
      stress: flags.stress ?? computed.stress,
    };
  }
}

function flagValues(f: GeomStepMetrics['convergedFlags']): boolean[] {
  return f ? Object.values(f).filter((v): v is boolean => typeof v === 'boolean') : [];
}

// ---------------------------------------------------------------------------
// Rules
// ---------------------------------------------------------------------------

interface Ctx {
  steps: GeomStepMetrics[];
  tol: GeomTolerances;
  converged: boolean;
  maxIter?: number;
  maxScf?: number;
  stressActive: boolean;
  castep: CastepDerived;
  input: GeomOptInput;
  crashed: boolean;
  truncated: boolean;
  nAtoms: number;
}

const TRUNCATION_RE = /truncat|incomplete|unexpected end|premature|\beof\b/i;

function ruleTruncatedOrCrashed(ctx: Ctx): DiagnosticIssue[] {
  const issues: DiagnosticIssue[] = [];
  const err = ctx.input.errData;
  if (err?.message?.trim()) {
    const stack = err.stack?.filter(Boolean) ?? [];
    issues.push({
      id: 'run-crashed',
      severity: 'error',
      title: 'CASTEP terminated with an error',
      summary: `${err.message.trim()}${stack.length ? ` (in ${stack[0]}${stack.length > 1 ? `, called from ${stack[1]}` : ''})` : ''}`,
      suggestion:
        'Fix the reported problem and restart from the last checkpoint with `continuation : default` (or `reuse`) in the .cell/.param seed.',
    });
  }
  const warnings = ctx.input.parseWarnings ?? [];
  const trunc = warnings.filter((w) => TRUNCATION_RE.test(w.message));
  if (trunc.length) {
    issues.push({
      id: 'run-truncated',
      severity: 'error',
      title: 'Output file is truncated',
      summary: `${trunc[0].message}${trunc[0].line ? ` (line ${trunc[0].line})` : ''}. The run was probably killed (walltime, out of memory or disk) before it finished; results after this point are missing.`,
      suggestion: 'Check the queue/scheduler logs and resubmit with `continuation : default` to resume the optimisation.',
    });
  }
  const others = warnings.filter((w) => !TRUNCATION_RE.test(w.message));
  if (others.length) {
    const shown = others
      .slice(0, 3)
      .map((w) => (w.line ? `line ${w.line}: ${w.message}` : w.message))
      .join('; ');
    issues.push({
      id: 'parse-warnings',
      severity: 'warning',
      title: `${others.length} parser warning${others.length === 1 ? '' : 's'}`,
      summary: `${shown}${others.length > 3 ? `; … and ${others.length - 3} more` : ''}. Some values may be missing from the analysis.`,
    });
  }
  return issues;
}

function trend(values: number[]): 'decreasing' | 'increasing' | 'stalled' | undefined {
  if (values.length < 3) return undefined;
  const first = values[0];
  const lastV = values[values.length - 1];
  if (first <= 0) return lastV > 0 ? 'increasing' : 'stalled';
  const ratio = lastV / first;
  if (ratio <= 0.8) return 'decreasing';
  if (ratio >= 1.2) return 'increasing';
  return 'stalled';
}

function ruleConvergence(ctx: Ctx): DiagnosticIssue[] {
  const { steps, tol } = ctx;
  if (!steps.length) return [];
  const final = steps[steps.length - 1];
  const taken = steps.length - 1;
  if (ctx.converged) {
    const parts = [
      finite(final.fMaxEvAng) ? `|F|max ${fmt(final.fMaxEvAng)} ≤ ${fmt(tol.forceEvAng)} eV/Å` : undefined,
      finite(final.dRMaxAng) ? `|dR|max ${fmt(final.dRMaxAng)} ≤ ${fmt(tol.dispAng)} Å` : undefined,
      finite(final.dEPerIonEv) ? `|dE|/ion ${fmt(Math.abs(final.dEPerIonEv))} ≤ ${fmt(tol.energyEvPerIon)} eV` : undefined,
      ctx.stressActive && finite(final.sMaxGpa) ? `Smax ${fmt(final.sMaxGpa)} ≤ ${fmt(tol.stressGpa)} GPa` : undefined,
    ].filter(Boolean);
    return [
      {
        id: 'converged',
        severity: 'success',
        title: 'Geometry optimisation converged',
        summary: `Converged after ${taken} step${taken === 1 ? '' : 's'}${parts.length ? `: ${parts.join(', ')}` : ''}.`,
        steps: [final.step],
      },
    ];
  }

  const failed: string[] = [];
  const f = final.convergedFlags ?? {};
  if (f.force === false) failed.push(`|F|max = ${fmt(final.fMaxEvAng, 'eV/Å')} (tol ${fmt(tol.forceEvAng)})`);
  if (f.disp === false) failed.push(`|dR|max = ${fmt(final.dRMaxAng, 'Å')} (tol ${fmt(tol.dispAng)})`);
  if (f.energy === false) failed.push(`dE/ion = ${fmt(final.dEPerIonEv === undefined ? undefined : Math.abs(final.dEPerIonEv), 'eV')} (tol ${fmt(tol.energyEvPerIon)})`);
  if (f.stress === false) failed.push(`Smax = ${fmt(final.sMaxGpa, 'GPa')} (tol ${fmt(tol.stressGpa)})`);

  const window = steps.slice(1).slice(-5);
  const fSeries = window.map((s) => s.fMaxEvAng).filter(finite);
  const eSeries = window.map((s) => (finite(s.dEPerIonEv) ? Math.abs(s.dEPerIonEv) : undefined)).filter(finite);
  const useForce = fSeries.length >= 3;
  const t = trend(useForce ? fSeries : eSeries);
  let trendText = '';
  const label = useForce ? '|F|max' : '|dE|/ion';
  const series = useForce ? fSeries : eSeries;
  if (t === 'decreasing') trendText = ` ${label} is still decreasing (${fmt(series[0])} → ${fmt(series[series.length - 1])} over the last ${series.length} steps), so the run was probably just stopped too early.`;
  else if (t === 'stalled') trendText = ` ${label} has stalled (${fmt(series[0])} → ${fmt(series[series.length - 1])} over the last ${series.length} steps).`;
  else if (t === 'increasing') trendText = ` ${label} is growing (${fmt(series[0])} → ${fmt(series[series.length - 1])} over the last ${series.length} steps).`;

  const hitMax = ctx.maxIter !== undefined && taken >= ctx.maxIter;
  const finished = !ctx.crashed && !ctx.truncated;
  const failedText = failed.length ? `Not satisfied at step ${final.step}: ${failed.join('; ')}.` : `Convergence criteria were not all met at step ${final.step}.`;

  if (hitMax) {
    return [
      {
        id: 'max-iter',
        severity: 'error',
        title: `Hit geom_max_iter (${ctx.maxIter} steps) without converging`,
        summary: `${failedText}${trendText}`,
        suggestion:
          t === 'decreasing'
            ? 'Progress is still being made: raise `geom_max_iter` and restart with `continuation : default`.'
            : 'Progress has stalled: see the oscillation diagnostics, tighten `elec_energy_tol`, or try `geom_method : LBFGS` or `TPSD`.',
        steps: [final.step],
      },
    ];
  }
  return [
    {
      id: 'not-converged',
      severity: finished ? 'warning' : 'info',
      title: finished ? 'Geometry optimisation did not converge' : 'Optimisation incomplete at end of output',
      summary: `${failedText}${trendText}`,
      suggestion:
        t === 'decreasing'
          ? 'Restart from the last step with `continuation : default` (and a larger `geom_max_iter` if needed).'
          : t === 'stalled'
            ? 'Residuals are not improving: tighten `elec_energy_tol`, check `grid_scale`/`fine_grid_scale`, or try a different `geom_method`.'
            : undefined,
      steps: [final.step],
    },
  ];
}

function ruleOscillation(ctx: Ctx): DiagnosticIssue[] {
  const { steps, tol } = ctx;
  const issues: DiagnosticIssue[] = [];
  const severity: DiagnosticSeverity = ctx.converged ? 'info' : 'warning';
  const suggestion =
    'Noisy forces or energies usually mean the electronic minimisation is too loose: tighten `elec_energy_tol` (or `elec_force_tol`), ' +
    'increase `grid_scale`/`fine_grid_scale` to remove egg-box effects, and for variable-cell runs use `finite_basis_corr : 2` and a converged `cut_off_energy`. ' +
    'You can also switch minimiser with `geom_method : LBFGS` or `TPSD`.';

  const noise = Math.max(1e-6, 0.5 * tol.energyEvPerIon);
  const uphill = steps.filter((s) => s.step >= 2 && finite(s.dEPerIonEv) && s.dEPerIonEv > noise).map((s) => s.step);
  const reduced = steps
    .filter((s) => {
      const l = s.trialLambdas;
      if (!l?.length) return false;
      const lastL = l[l.length - 1];
      return lastL < 0.999 && (l.length > 1 ? lastL < l[0] : true);
    })
    .map((s) => s.step);

  const reasons: string[] = [];
  const affected = new Set<number>();
  if (uphill.length >= 2) {
    reasons.push(`the enthalpy rose on ${uphill.length} steps (${stepList(uphill)}), which a line-searching minimiser should avoid`);
    uphill.forEach((s) => affected.add(s));
  }
  if (reduced.length >= 3) {
    reasons.push(`the BFGS trial step had to be shortened (λ < 1) on ${reduced.length} steps (${stepList(reduced)})`);
    reduced.forEach((s) => affected.add(s));
  }
  if (reasons.length) {
    issues.push({
      id: 'oscillation',
      severity,
      title: 'Energy/force oscillation (optimiser thrashing)',
      summary: `Over the run ${reasons.join(' and ')}.`,
      suggestion,
      steps: [...affected].sort((a, b) => a - b),
    });
  }

  const tail = steps.slice(1).slice(-6);
  if (!ctx.converged && tail.length >= 4 && tail.every((s) => finite(s.fMaxEvAng) && finite(s.dEPerIonEv))) {
    const forces = tail.map((s) => s.fMaxEvAng as number);
    const above = forces.every((x) => x > tol.forceEvAng);
    const flat = relativeSpread(forces) < 0.3;
    const tiny = tail.every((s) => Math.abs(s.dEPerIonEv as number) <= Math.max(5 * tol.energyEvPerIon, 1e-4));
    if (above && flat && tiny) {
      issues.push({
        id: 'force-plateau',
        severity: 'warning',
        title: '|F|max plateau above tolerance',
        summary: `Over the last ${tail.length} steps |F|max stays at ${fmt(Math.min(...forces))}–${fmt(Math.max(...forces))} eV/Å (tol ${fmt(tol.forceEvAng)}) while |dE|/ion is below ${fmt(Math.max(...tail.map((s) => Math.abs(s.dEPerIonEv as number))))} eV. The energy surface is flat but the forces do not go to zero, which points to numerical noise in the forces.`,
        suggestion,
        steps: tail.map((s) => s.step),
      });
    }
  }
  return issues;
}

function ruleScf(ctx: Ctx): DiagnosticIssue[] {
  const withScf = ctx.steps.filter((s) => s.scfCount !== undefined);
  if (!withScf.length) return [];
  const issues: DiagnosticIssue[] = [];
  const failed = withScf.filter((s) => s.scfConverged === false).map((s) => s.step);
  const slow = withScf
    .filter((s) => s.scfConverged !== false && ((s.scfCount ?? 0) >= SCF_HIGH_CYCLES || (ctx.maxScf !== undefined && (s.scfCount ?? 0) >= ctx.maxScf)))
    .map((s) => s.step);
  const sloshing = withScf.filter((s) => s.scfOscillating).map((s) => s.step);
  const cap = ctx.maxScf !== undefined ? ` (max_scf_cycles = ${ctx.maxScf})` : '';

  if (failed.length) {
    const worst = withScf.filter((s) => failed.includes(s.step)).reduce((m, s) => Math.max(m, s.scfCount ?? 0), 0);
    issues.push({
      id: 'scf-not-converged',
      severity: 'error',
      title: 'SCF did not converge',
      summary: `The electronic minimisation failed to converge at ionic step${failed.length === 1 ? '' : 's'} ${stepList(failed)}${cap}; up to ${worst} cycles were used. Forces from unconverged SCF are unreliable and will derail the optimiser.`,
      suggestion:
        'Increase `max_scf_cycles`, reduce `mix_charge_amp` (e.g. 0.1–0.3) or increase `mix_history_length`, check `metals_method`/`smearing_width` for metals, and consider `spin_fix` or `nextra_bands` for difficult systems.',
      steps: failed,
    });
  }
  if (slow.length) {
    issues.push({
      id: 'scf-slow',
      severity: 'warning',
      title: 'Slow SCF convergence',
      summary: `SCF needed ≥ ${SCF_HIGH_CYCLES}${ctx.maxScf !== undefined ? ` or reached the ${ctx.maxScf}-cycle cap` : ''} cycles at step${slow.length === 1 ? '' : 's'} ${stepList(slow)}.`,
      suggestion: 'Adjust the density mixing (`mix_charge_amp`, `mix_history_length`, `mix_cut_off_energy`) or start from a better wavefunction guess.',
      steps: slow,
    });
  }
  if (sloshing.length) {
    issues.push({
      id: 'scf-sloshing',
      severity: 'warning',
      title: 'Charge sloshing in SCF',
      summary: `The density residual oscillates instead of decaying at step${sloshing.length === 1 ? '' : 's'} ${stepList(sloshing)}, typical of charge sloshing in large or metallic cells.`,
      suggestion: 'Lower `mix_charge_amp`, switch to `mix_scheme : Pulay` with a longer `mix_history_length`, or use `mix_metric_q` for elongated cells.',
      steps: sloshing,
    });
  }
  return issues;
}

function ruleCellStress(ctx: Ctx): DiagnosticIssue[] {
  const issues: DiagnosticIssue[] = [];
  const vols = ctx.steps.filter((s) => finite(s.volumeAng3));
  if (vols.length) {
    const v0 = vols[0].volumeAng3 as number;
    const vEnd = vols[vols.length - 1].volumeAng3 as number;
    const bad = vols.filter((s) => (s.volumeAng3 as number) <= 0).map((s) => s.step);
    const collapsed = vols.filter((s) => v0 > 0 && (s.volumeAng3 as number) < VOLUME_COLLAPSE_RATIO * v0).map((s) => s.step);
    const pct = v0 > 0 ? ((vEnd - v0) / v0) * 100 : 0;
    if (bad.length || collapsed.length) {
      const steps = [...new Set([...bad, ...collapsed])];
      issues.push({
        id: 'volume-collapse',
        severity: 'error',
        title: bad.length ? 'Non-positive cell volume' : 'Cell volume collapsed',
        summary: bad.length
          ? `The cell volume became non-positive at step${bad.length === 1 ? '' : 's'} ${stepList(bad)}; the lattice is degenerate.`
          : `The cell volume dropped to below ${VOLUME_COLLAPSE_RATIO * 100}% of its initial value (${fmt(v0, 'Å³')} → ${fmt(Math.min(...collapsed.map((s) => vols.find((v) => v.step === s)!.volumeAng3 as number)), 'Å³')}) at step${collapsed.length === 1 ? '' : 's'} ${stepList(collapsed)}.`,
        suggestion:
          'Check the starting structure and cut-off convergence. Pulay stress from a too-low `cut_off_energy` can crush a cell; use `finite_basis_corr : 2`, fix the cell (`fix_all_cell : true`), or relax ions first.',
        steps,
      });
    } else if (Math.abs(pct) > VOLUME_CHANGE_WARN_PCT) {
      issues.push({
        id: 'volume-change',
        severity: 'warning',
        title: 'Large cell volume change',
        summary: `Volume changed by ${pct > 0 ? '+' : ''}${pct.toFixed(1)}% (${fmt(v0, 'Å³')} → ${fmt(vEnd, 'Å³')}). Changes above ${VOLUME_CHANGE_WARN_PCT}% usually mean the starting cell was far from equilibrium or the basis set is not converged for stress.`,
        suggestion: 'Verify the starting lattice and `cut_off_energy` convergence, enable `finite_basis_corr : 2` for variable-cell runs, and re-run from the relaxed cell to check the energy basis is consistent.',
        steps: [vols[0].step, vols[vols.length - 1].step],
      });
    }
  }
  const final = last(ctx.steps);
  if (ctx.stressActive && final && finite(final.sMaxGpa) && final.sMaxGpa > RESIDUAL_STRESS_FACTOR * ctx.tol.stressGpa) {
    issues.push({
      id: 'residual-stress',
      severity: 'warning',
      title: 'Large residual stress',
      summary: `Smax is ${fmt(final.sMaxGpa, 'GPa')} at the last step, more than ${RESIDUAL_STRESS_FACTOR}× the tolerance (${fmt(ctx.tol.stressGpa, 'GPa')}). The cell is still far from its equilibrium shape/volume.`,
      suggestion: 'Continue the optimisation, or check `external_pressure` and `finite_basis_corr` if the stress does not decrease.',
      steps: [final.step],
    });
  }
  return issues;
}

function ruleConstraintsDisplacements(ctx: Ctx): DiagnosticIssue[] {
  const issues: DiagnosticIssue[] = [];
  const infos = ctx.castep.infos;
  let unsatisfied: CastepStepInfo['unsatisfiedConstraints'] = [];
  let step: number | undefined;
  for (let i = infos.length - 1; i >= 0; i--) {
    if (infos[i].hasConstraints) {
      unsatisfied = infos[i].unsatisfiedConstraints;
      step = i;
      break;
    }
  }
  if (step === undefined && ctx.castep.runLevelConstraints.length) unsatisfied = ctx.castep.runLevelConstraints;
  if (unsatisfied.length) {
    const text = unsatisfied
      .slice(0, 4)
      .map((c) => `${c.type}: current ${fmt(c.current)}${c.target !== undefined ? ` vs target ${fmt(c.target)}` : ''}`)
      .join('; ');
    issues.push({
      id: 'constraint-unsatisfied',
      severity: 'warning',
      title: `${unsatisfied.length} internal constraint${unsatisfied.length === 1 ? '' : 's'} not satisfied`,
      summary: `${text}${unsatisfied.length > 4 ? `; … and ${unsatisfied.length - 4} more` : ''}.`,
      suggestion: 'Check the `%block ionic_constraints` / internal constraint targets are reachable from the starting geometry (conflicting or redundant constraints are common), and that atoms are not fixed in conflict.',
      steps: step !== undefined ? [step] : undefined,
    });
  }

  const spikes = ctx.steps.filter((s) => s.step >= 1 && finite(s.dRMaxAng) && s.dRMaxAng > DISP_SPIKE_ANG).map((s) => s.step);
  if (spikes.length) {
    const biggest = ctx.steps.filter((s) => spikes.includes(s.step)).reduce((a, b) => ((a.dRMaxAng as number) >= (b.dRMaxAng as number) ? a : b));
    issues.push({
      id: 'displacement-spike',
      severity: 'warning',
      title: 'Large atomic displacement',
      summary: `Atoms moved by up to ${fmt(biggest.dRMaxAng, 'Å')} in one step (step ${biggest.step}${biggest.maxForceSpecies ? `, largest force on ${biggest.maxForceSpecies}` : ''}); steps above ${DISP_SPIKE_ANG} Å: ${stepList(spikes)}. This often means a bad initial Hessian, a very strained start, or atoms hopping between sites.`,
      suggestion: 'Inspect the trajectory around these steps. Try a smaller initial step by increasing `geom_modulus_est`, relax with `geom_method : TPSD` first, or check for overlapping atoms in the input.',
      steps: spikes,
    });
  }
  return issues;
}

const SEVERITY_RANK: Record<DiagnosticSeverity, number> = { error: 0, warning: 1, info: 2, success: 3 };

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/** Analyse a geometry optimisation from `.geom` frames and/or parsed `.castep` runs, plus `.err` and parser warnings. */
export function analyzeGeomOpt(input: GeomOptInput): GeomOptAnalysis {
  const frames = input.geomFrames ?? [];
  const runs = input.castepRuns ?? [];
  const castep = castepDerive(runs);
  const fromFrames = frames.length ? framesToSteps(frames) : null;
  const nAtoms = fromFrames?.nAtoms || castep.nAtoms || 0;

  const tolerances = resolveTolerances(castep);
  const steps = mergeSteps(fromFrames?.steps ?? [], castep.infos, nAtoms);

  const castepHasStress = castep.infos.some((i) => i.criteria.stress);
  const vols = steps.map((s) => s.volumeAng3).filter(finite);
  const cellVaries = vols.length > 1 && Math.abs(Math.max(...vols) - Math.min(...vols)) > 1e-6 * Math.max(...vols);
  const stressActive = castepHasStress || cellVaries;
  fillFlags(steps, tolerances, stressActive);

  const finalStep = last(steps);
  const flags = flagValues(finalStep?.convergedFlags);
  let converged: boolean;
  if (!finalStep) converged = false;
  else if (flags.length) converged = flags.every(Boolean) && (steps.length > 1 || castep.finalConfigPresent);
  else converged = castep.finalConfigPresent;

  const truncated = (input.parseWarnings ?? []).some((w) => TRUNCATION_RE.test(w.message));
  const crashed = !!input.errData?.message?.trim();

  const ctx: Ctx = {
    steps,
    tol: tolerances,
    converged,
    maxIter: castep.maxIter,
    maxScf: castep.maxScf,
    stressActive,
    castep,
    input,
    crashed,
    truncated,
    nAtoms,
  };

  const head = ruleTruncatedOrCrashed(ctx);
  const body: DiagnosticIssue[] = [];
  if (!steps.length) {
    body.push({
      id: 'no-geom-data',
      severity: crashed || truncated ? 'info' : 'warning',
      title: 'No geometry optimisation steps found',
      summary: 'Neither the .geom frames nor the .castep output contain any optimisation iterations to analyse.',
      suggestion: 'Check that the run used `task : GeometryOptimization` and that the .geom/.castep files belong to the same seed.',
    });
  } else {
    body.push(...ruleConvergence(ctx), ...ruleOscillation(ctx), ...ruleScf(ctx), ...ruleCellStress(ctx), ...ruleConstraintsDisplacements(ctx));
  }
  body.sort((a, b) => SEVERITY_RANK[a.severity] - SEVERITY_RANK[b.severity]);

  const first = steps[0];
  const energyOf = (s?: GeomStepMetrics) => s?.enthalpyEv ?? s?.energyEv;
  const initialEnergyEv = energyOf(first);
  const finalEnergyEv = energyOf(finalStep);
  const v0 = vols[0];
  const vEnd = vols[vols.length - 1];

  return {
    steps,
    tolerances,
    converged,
    minimiser: castep.minimiser,
    nAtoms,
    issues: [...head, ...body],
    summary: {
      totalSteps: Math.max(0, steps.length - 1),
      initialEnergyEv,
      finalEnergyEv,
      deltaEnergyEv: finite(initialEnergyEv) && finite(finalEnergyEv) ? finalEnergyEv - initialEnergyEv : undefined,
      finalFMaxEvAng: finalStep?.fMaxEvAng,
      finalSMaxGpa: finalStep?.sMaxGpa,
      volumeChangePct: finite(v0) && finite(vEnd) && v0 > 0 ? ((vEnd - v0) / v0) * 100 : undefined,
    },
  };
}
