import { describe, expect, it } from 'vitest';
import type { CastepRun, MdGeomFrame, ScfCycle } from 'castep-outputs-wasm';
import { analyzeGeomOpt, DEFAULT_GEOM_TOLERANCES } from './geom-opt';
import { BOHR_TO_ANG, HARTREE_TO_EV, HA_PER_BOHR3_TO_GPA, HA_PER_BOHR_TO_EV_PER_ANG } from '../adapters/units';

// ---------------------------------------------------------------------------
// Builders
// ---------------------------------------------------------------------------

interface FrameSpec {
  /** Enthalpy in eV (2 ions). */
  e: number;
  /** |F|max in eV/Å. */
  f: number;
  /** Displacement of ion 1 along x since the previous frame, in Å. */
  dr?: number;
  /** Stress component in GPa. */
  s?: number;
  /** Cell edge in Å (cubic). Defaults to 5. */
  edge?: number;
}

function makeFrames(specs: FrameSpec[]): MdGeomFrame[] {
  let x = 1;
  return specs.map((spec, i) => {
    x += (spec.dr ?? 0) / BOHR_TO_ANG;
    const edge = (spec.edge ?? 5) / BOHR_TO_ANG;
    const frame: Record<string, unknown> = {
      time: i,
      energy: [spec.e / HARTREE_TO_EV, spec.e / HARTREE_TO_EV],
      lattice_vectors: [
        [edge, 0, 0],
        [0, edge, 0],
        [0, 0, edge],
      ],
      ions: [
        { species: 'Si', index: 1, position: [x, 1, 1], force: [spec.f / HA_PER_BOHR_TO_EV_PER_ANG, 0, 0] },
        { species: 'Si:1', index: 2, position: [4, 4, 4], force: [0, spec.f / 3 / HA_PER_BOHR_TO_EV_PER_ANG, 0] },
      ],
    };
    if (spec.s !== undefined) {
      const sv = spec.s / HA_PER_BOHR3_TO_GPA;
      frame.stress = [
        [sv, 0, 0],
        [0, 0, 0],
        [0, 0, 0],
      ];
    }
    return frame as unknown as MdGeomFrame;
  });
}

const cleanSpecs: FrameSpec[] = [
  { e: -100.0, f: 0.5 },
  { e: -100.5, f: 0.3, dr: 0.2 },
  { e: -100.7, f: 0.15, dr: 0.1 },
  { e: -100.78, f: 0.08, dr: 0.05 },
  { e: -100.8, f: 0.04, dr: 0.02 },
  { e: -100.80015, f: 0.02, dr: 0.005 },
  { e: -100.800154, f: 0.01, dr: 0.0005 },
];

function scfCycles(n: number, residual: (i: number) => number | undefined = (i) => 10 ** -(i + 1)): ScfCycle[] {
  return Array.from({ length: n }, (_, i) => ({
    energy: -100 - i * 0.001,
    energy_gain: i === 0 ? undefined : 1e-3 / (i + 1),
    fermi_energy: 0,
    time: i,
    density_residual: residual(i),
  })) as unknown as ScfCycle[];
}

interface IterSpec {
  enthalpy: number;
  f?: number;
  criteria?: { de: [number, number, boolean]; f: [number, number, boolean]; dr: [number, number, boolean]; s?: [number, number, boolean] };
  scf?: ScfCycle[];
  trial?: number[];
  warning?: string[];
  constraints?: unknown[];
}

function makeIteration(spec: IterSpec): CastepRun {
  const row = (t: [number, number, boolean]) => ({ value: t[0], tolerance: t[1], converged: t[2] });
  const it: Record<string, unknown> = { enthalpy: [spec.enthalpy] };
  if (spec.criteria) {
    const c = spec.criteria;
    it.minimisation = [
      { de_ion: row(c.de), f_max: row(c.f), dr_max: row(c.dr), ...(c.s ? { smax: row(c.s) } : {}) },
    ];
  }
  if (spec.f !== undefined) {
    it.forces = { non_descript: [[{ species: 'Si', index: 1, value: [spec.f, 0, 0] }, { species: 'Si', index: 2, value: [0, 0, 0] }]] };
  }
  if (spec.scf) it.scf = [spec.scf];
  if (spec.trial) it.geom_opt = { trial: spec.trial };
  if (spec.warning) it.warning = spec.warning;
  if (spec.constraints) it.internal_constraints = spec.constraints;
  return it as unknown as CastepRun;
}

function makeRun(iterations: CastepRun[], options: Record<string, Record<string, unknown>> = {}, extra: Record<string, unknown> = {}): CastepRun {
  return {
    options,
    initial_positions: [
      { species: 'Si', index: 1, value: [0, 0, 0] },
      { species: 'Si', index: 2, value: [0.25, 0.25, 0.25] },
    ],
    geom_opt: { iterations },
    ...extra,
  } as unknown as CastepRun;
}

const byId = (a: ReturnType<typeof analyzeGeomOpt>, id: string) => a.issues.find((i) => i.id === id);

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

describe('analyzeGeomOpt: .geom trajectories', () => {
  it('reports a cleanly converging trajectory as converged with a success diagnostic', () => {
    const a = analyzeGeomOpt({ geomFrames: makeFrames(cleanSpecs) });
    expect(a.converged).toBe(true);
    expect(a.nAtoms).toBe(2);
    expect(a.tolerances).toEqual(DEFAULT_GEOM_TOLERANCES);
    expect(a.summary.totalSteps).toBe(6);
    expect(a.summary.initialEnergyEv).toBeCloseTo(-100.0, 8);
    expect(a.summary.finalEnergyEv).toBeCloseTo(-100.800154, 8);
    expect(a.summary.deltaEnergyEv).toBeCloseTo(-0.800154, 8);
    expect(a.summary.finalFMaxEvAng).toBeCloseTo(0.01, 8);
    expect(a.steps[0].fMaxEvAng).toBeCloseTo(0.5, 8);
    expect(a.steps[0].maxForceAtomIdx).toBe(0);
    expect(a.steps[0].maxForceSpecies).toBe('Si');
    expect(a.steps[1].dEPerIonEv).toBeCloseTo(-0.25, 8);
    expect(a.steps[1].dRMaxAng).toBeCloseTo(0.2, 6);
    expect(a.steps[6].convergedFlags).toEqual({ energy: true, force: true, disp: true, stress: undefined });

    const ok = byId(a, 'converged');
    expect(ok?.severity).toBe('success');
    expect(a.issues.filter((i) => i.severity === 'error' || i.severity === 'warning')).toEqual([]);
  });

  it('flags energy oscillation with the affected step indices', () => {
    const specs: FrameSpec[] = [
      { e: -100.0, f: 0.6 },
      { e: -100.3, f: 0.4, dr: 0.1 },
      { e: -100.2, f: 0.35, dr: 0.1 }, // uphill
      { e: -100.35, f: 0.33, dr: 0.1 },
      { e: -100.25, f: 0.32, dr: 0.1 }, // uphill
      { e: -100.36, f: 0.31, dr: 0.1 },
      { e: -100.28, f: 0.3, dr: 0.1 }, // uphill
    ];
    const a = analyzeGeomOpt({ geomFrames: makeFrames(specs) });
    expect(a.converged).toBe(false);
    const osc = byId(a, 'oscillation');
    expect(osc).toBeDefined();
    expect(osc?.severity).toBe('warning');
    expect(osc?.steps).toEqual([2, 4, 6]);
    expect(osc?.suggestion).toMatch(/elec_energy_tol/);
    expect(osc?.suggestion).toMatch(/grid_scale/);
    expect(osc?.suggestion).toMatch(/finite_basis_corr/);
    expect(osc?.suggestion).toMatch(/LBFGS/);
  });

  it('flags repeated trial-step shortening from castep lambdas', () => {
    const iters = [
      makeIteration({ enthalpy: -10 }),
      makeIteration({ enthalpy: -10.1, trial: [1, 0.4] }),
      makeIteration({ enthalpy: -10.15, trial: [0.5] }),
      makeIteration({ enthalpy: -10.17, trial: [1, 0.3] }),
      makeIteration({ enthalpy: -10.18, trial: [1] }),
    ];
    const a = analyzeGeomOpt({ castepRuns: [makeRun(iters)] });
    const osc = byId(a, 'oscillation');
    expect(osc?.steps).toEqual([1, 2, 3]);
    expect(osc?.summary).toMatch(/λ < 1/);
  });

  it('flags an |F|max plateau above tolerance with a tiny energy change', () => {
    const specs: FrameSpec[] = [
      { e: -50.0, f: 0.6 },
      { e: -50.1, f: 0.4, dr: 0.1 },
      { e: -50.2, f: 0.2, dr: 0.1 },
      { e: -50.2001, f: 0.12, dr: 0.01 },
      { e: -50.20015, f: 0.12, dr: 0.01 },
      { e: -50.20019, f: 0.115, dr: 0.01 },
      { e: -50.20022, f: 0.12, dr: 0.01 },
      { e: -50.20024, f: 0.118, dr: 0.01 },
      { e: -50.20025, f: 0.119, dr: 0.01 },
      { e: -50.20026, f: 0.117, dr: 0.01 },
    ];
    const a = analyzeGeomOpt({ geomFrames: makeFrames(specs) });
    expect(a.converged).toBe(false);
    const plateau = byId(a, 'force-plateau');
    expect(plateau).toBeDefined();
    expect(plateau?.steps).toEqual([4, 5, 6, 7, 8, 9]);
  });

  it('reports which criteria failed on an unconverged run and that it is still decreasing', () => {
    const specs: FrameSpec[] = [
      { e: -100.0, f: 0.9 },
      { e: -100.4, f: 0.7, dr: 0.1 },
      { e: -100.6, f: 0.5, dr: 0.08 },
      { e: -100.7, f: 0.35, dr: 0.06 },
      { e: -100.76, f: 0.22, dr: 0.04 },
      { e: -100.79, f: 0.12, dr: 0.02 },
    ];
    const a = analyzeGeomOpt({ geomFrames: makeFrames(specs) });
    expect(a.converged).toBe(false);
    const issue = byId(a, 'not-converged');
    expect(issue?.severity).toBe('warning');
    expect(issue?.summary).toMatch(/\|F\|max = 0\.120/);
    expect(issue?.summary).toMatch(/\|dR\|max/);
    expect(issue?.summary).toMatch(/dE\/ion/);
    expect(issue?.summary).toMatch(/still decreasing/);
    expect(issue?.suggestion).toMatch(/continuation/);
    expect(a.steps[5].convergedFlags).toMatchObject({ energy: false, force: false, disp: false });
  });

  it('reports hitting geom_max_iter with the failing criteria and a stalled residual', () => {
    const crit = (f: number): IterSpec['criteria'] => ({
      de: [1e-4, 2e-5, false],
      f: [f, 0.05, false],
      dr: [0.01, 1e-3, false],
    });
    const iters = [0.2, 0.19, 0.2, 0.19, 0.2, 0.19].map((f, i) => makeIteration({ enthalpy: -10 - i * 0.001, criteria: crit(f), f }));
    const run = makeRun(iters, { 'geometry optimization parameters': { 'max. number of steps': 5, 'optimization method': 'BFGS' } });
    const a = analyzeGeomOpt({ castepRuns: [run] });
    expect(a.converged).toBe(false);
    expect(a.minimiser).toBe('BFGS');
    expect(a.tolerances).toMatchObject({ source: 'castep', forceEvAng: 0.05, dispAng: 1e-3, energyEvPerIon: 2e-5 });
    const issue = byId(a, 'max-iter');
    expect(issue?.severity).toBe('error');
    expect(issue?.title).toMatch(/geom_max_iter \(5/);
    expect(issue?.summary).toMatch(/stalled/);
  });

  it('uses castep convergence tables for flags and tolerances', () => {
    const iters = [
      makeIteration({ enthalpy: -10, criteria: { de: [0, 1e-5, false], f: [0.4, 0.05, false], dr: [0, 1e-3, false], s: [1.2, 0.1, false] } }),
      makeIteration({ enthalpy: -10.5, criteria: { de: [2e-6, 1e-5, true], f: [0.01, 0.05, true], dr: [5e-4, 1e-3, true], s: [0.05, 0.1, true] } }),
    ];
    const a = analyzeGeomOpt({ castepRuns: [makeRun(iters)] });
    expect(a.converged).toBe(true);
    expect(a.tolerances.source).toBe('castep');
    expect(a.tolerances.stressGpa).toBeCloseTo(0.1);
    expect(a.steps[1].convergedFlags).toEqual({ energy: true, force: true, disp: true, stress: true });
    expect(byId(a, 'converged')?.severity).toBe('success');
  });
});

describe('analyzeGeomOpt: truncated / crashed runs', () => {
  it('surfaces the .err message first as an error', () => {
    const a = analyzeGeomOpt({
      geomFrames: makeFrames(cleanSpecs.slice(0, 3)),
      errData: { message: 'Error in electronic minimisation: out of memory', stack: ['electronic_minimise', 'geom_optimise'] },
    });
    expect(a.converged).toBe(false);
    expect(a.issues[0].id).toBe('run-crashed');
    expect(a.issues[0].severity).toBe('error');
    expect(a.issues[0].summary).toMatch(/out of memory/);
    expect(a.issues[0].summary).toMatch(/electronic_minimise/);
    expect(byId(a, 'not-converged')?.severity).toBe('info');
  });

  it('surfaces a truncated-frame parser warning as an error and keeps other warnings separate', () => {
    const a = analyzeGeomOpt({
      geomFrames: makeFrames(cleanSpecs.slice(0, 4)),
      parseWarnings: [
        { line: 120, message: 'truncated frame: file ends inside ion block' },
        { message: 'unreadable force tag' },
      ],
    });
    expect(a.issues[0].id).toBe('run-truncated');
    expect(a.issues[0].severity).toBe('error');
    expect(a.issues[0].summary).toMatch(/line 120/);
    const pw = byId(a, 'parse-warnings');
    expect(pw?.severity).toBe('warning');
    expect(pw?.summary).toMatch(/unreadable force tag/);
    expect(a.converged).toBe(false);
  });

  it('reports a missing-data warning when there is nothing to analyse', () => {
    const a = analyzeGeomOpt({});
    expect(a.steps).toEqual([]);
    expect(a.converged).toBe(false);
    expect(byId(a, 'no-geom-data')).toBeDefined();
    expect(a.summary.totalSteps).toBe(0);
  });
});

describe('analyzeGeomOpt: SCF problems in .castep geometry optimisation', () => {
  it('flags the ionic step whose SCF did not converge', () => {
    const iters = [
      makeIteration({ enthalpy: -10, scf: scfCycles(12) }),
      makeIteration({ enthalpy: -10.1, scf: scfCycles(14) }),
      makeIteration({ enthalpy: -10.05, scf: scfCycles(50), warning: ['SCF cycles performed but system has not reached the groundstate.'] }),
      makeIteration({ enthalpy: -10.12, scf: scfCycles(13) }),
    ];
    const run = makeRun(iters, { 'electronic minimization': { 'max. number of SCF cycles': 50 } });
    const a = analyzeGeomOpt({ castepRuns: [run] });
    expect(a.steps.map((s) => s.scfCount)).toEqual([11, 13, 49, 12]);
    expect(a.steps[2].scfConverged).toBe(false);
    const issue = byId(a, 'scf-not-converged');
    expect(issue?.severity).toBe('error');
    expect(issue?.steps).toEqual([2]);
    expect(issue?.summary).toMatch(/max_scf_cycles = 50/);
    expect(issue?.suggestion).toMatch(/mix_charge_amp/);
  });

  it('flags a high SCF cycle count that still converged', () => {
    const iters = [makeIteration({ enthalpy: -10, scf: scfCycles(10) }), makeIteration({ enthalpy: -10.1, scf: scfCycles(46) })];
    const a = analyzeGeomOpt({ castepRuns: [makeRun(iters, { 'electronic minimization': { 'max. number of SCF cycles': 100 } })] });
    expect(byId(a, 'scf-not-converged')).toBeUndefined();
    expect(byId(a, 'scf-slow')?.steps).toEqual([1]);
  });

  it('flags charge sloshing from an oscillating density residual', () => {
    const slosh = (i: number) => (i === 0 ? undefined : 1e-2 * (i % 2 === 0 ? 3 : 1));
    const iters = [makeIteration({ enthalpy: -10, scf: scfCycles(10) }), makeIteration({ enthalpy: -10.1, scf: scfCycles(20, slosh) })];
    const a = analyzeGeomOpt({ castepRuns: [makeRun(iters)] });
    expect(byId(a, 'scf-sloshing')?.steps).toEqual([1]);
  });
});

describe('analyzeGeomOpt: cell, stress, constraints and displacements', () => {
  it('flags a large volume change', () => {
    const specs: FrameSpec[] = [
      { e: -10, f: 0.3, s: 2, edge: 5 },
      { e: -10.2, f: 0.2, s: 1, edge: 5.4, dr: 0.01 },
      { e: -10.3, f: 0.1, s: 0.8, edge: 5.8, dr: 0.01 },
    ];
    const a = analyzeGeomOpt({ geomFrames: makeFrames(specs) });
    const issue = byId(a, 'volume-change');
    expect(issue?.severity).toBe('warning');
    expect(a.summary.volumeChangePct).toBeCloseTo(((5.8 / 5) ** 3 - 1) * 100, 4);
    expect(byId(a, 'residual-stress')?.severity).toBe('warning');
  });

  it('flags a collapsing cell as an error', () => {
    const specs: FrameSpec[] = [
      { e: -10, f: 0.3, edge: 5 },
      { e: -10.2, f: 0.2, edge: 3.5, dr: 0.01 },
    ];
    const a = analyzeGeomOpt({ geomFrames: makeFrames(specs) });
    const issue = byId(a, 'volume-collapse');
    expect(issue?.severity).toBe('error');
    expect(issue?.steps).toEqual([1]);
    expect(byId(a, 'volume-change')).toBeUndefined();
  });

  it('does not flag residual stress for a fixed cell', () => {
    const specs: FrameSpec[] = [
      { e: -10, f: 0.3, s: 9 },
      { e: -10.2, f: 0.2, s: 9, dr: 0.01 },
    ];
    const a = analyzeGeomOpt({ geomFrames: makeFrames(specs) });
    expect(byId(a, 'residual-stress')).toBeUndefined();
    expect(a.summary.finalSMaxGpa).toBeCloseTo(9, 6);
  });

  it('flags unsatisfied internal constraints and large mid-run displacement spikes', () => {
    const specs: FrameSpec[] = [
      { e: -10, f: 0.5 },
      { e: -10.5, f: 0.4, dr: 0.8 },
      { e: -10.6, f: 0.3, dr: 0.05 },
      { e: -10.65, f: 0.25, dr: 0.04 },
    ];
    const iters = specs.map((_, i) =>
      makeIteration({
        enthalpy: specs[i].e,
        constraints: i === specs.length - 1 ? [{ type: 'Bond', target: 3.0, current: 2.4, satisfied: false, constraints: {} }, { type: 'Angle', target: undefined, current: 90, satisfied: true, constraints: {} }] : undefined,
      }),
    );
    const a = analyzeGeomOpt({ geomFrames: makeFrames(specs), castepRuns: [makeRun(iters)] });
    const c = byId(a, 'constraint-unsatisfied');
    expect(c?.severity).toBe('warning');
    expect(c?.summary).toMatch(/Bond: current 2\.40 vs target 3\.00/);
    const spike = byId(a, 'displacement-spike');
    expect(spike?.steps).toEqual([1]);
    expect(spike?.summary).toMatch(/0\.800 Å/);
  });

  it('measures displacements with the minimum image convention', () => {
    const frames = makeFrames([
      { e: -10, f: 0.3 },
      { e: -10.1, f: 0.2 },
    ]);
    const edgeBohr = 5 / BOHR_TO_ANG;
    // Ion 1 wraps from x = 1 to x = 1 + edge - 0.1 Å, which is a 0.1 Å move in the periodic cell.
    frames[1].ions[0].position = [1 + edgeBohr - 0.1 / BOHR_TO_ANG, 1, 1];
    const a = analyzeGeomOpt({ geomFrames: frames });
    expect(a.steps[1].dRMaxAng).toBeCloseTo(0.1, 6);
  });
});
