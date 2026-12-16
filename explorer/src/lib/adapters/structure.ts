import type { CastepRun, CellData, MdGeomFrame } from 'castep-outputs-wasm';
import type { Crystal, Site } from 'matterviz/structure';
import { BOHR_TO_ANG, HA_PER_BOHR_TO_EV_PER_ANG, mat3Det } from './units';
import type { Mat3, Vec3 } from './units';

type ElementSymbol = Site['species'][number]['element'];

export interface RawSite {
  species: string;
  abc?: Vec3;
  xyz?: Vec3;
  label?: string;
  properties?: Record<string, unknown>;
}

/** Look up a key on a plain object or a `Map` (the wasm types claim `Map`, the runtime gives objects). */
export function getKey<T = unknown>(container: unknown, key: string): T | undefined {
  if (!container) return undefined;
  if (container instanceof Map) return container.get(key) as T | undefined;
  return (container as Record<string, unknown>)[key] as T | undefined;
}

export function entriesOf<T = unknown>(container: unknown): Array<[string, T]> {
  if (!container) return [];
  if (container instanceof Map) return [...container.entries()] as Array<[string, T]>;
  return Object.entries(container as Record<string, T>);
}

/** `Si:1` -> `Si`, `N:Tag` -> `N`. Normalises case to `Xx`. */
export function stripSpeciesTag(species: string): string {
  const base = species.split(':')[0].trim();
  if (!base) return base;
  return base[0].toUpperCase() + base.slice(1).toLowerCase();
}

export function isFiniteVec3(v: unknown): v is Vec3 {
  return Array.isArray(v) && v.length === 3 && v.every((x) => typeof x === 'number' && Number.isFinite(x));
}

export function isFiniteMat3(m: unknown): m is Mat3 {
  return Array.isArray(m) && m.length === 3 && m.every(isFiniteVec3);
}

export function mat3Inverse(m: Mat3): Mat3 | null {
  const det = mat3Det(m);
  if (!Number.isFinite(det) || Math.abs(det) < 1e-12) return null;
  const [[a, b, c], [d, e, f], [g, h, i]] = m;
  const inv = 1 / det;
  return [
    [(e * i - f * h) * inv, (c * h - b * i) * inv, (b * f - c * e) * inv],
    [(f * g - d * i) * inv, (a * i - c * g) * inv, (c * d - a * f) * inv],
    [(d * h - e * g) * inv, (b * g - a * h) * inv, (a * e - b * d) * inv],
  ];
}

/** Row-vector convention: `xyz = abc . M`. */
export function fracToCart(abc: Vec3, m: Mat3): Vec3 {
  return [
    abc[0] * m[0][0] + abc[1] * m[1][0] + abc[2] * m[2][0],
    abc[0] * m[0][1] + abc[1] * m[1][1] + abc[2] * m[2][1],
    abc[0] * m[0][2] + abc[1] * m[1][2] + abc[2] * m[2][2],
  ];
}

/** `abc = xyz . M^-1`, given the already inverted matrix. */
export function cartToFrac(xyz: Vec3, inv: Mat3): Vec3 {
  return fracToCart(xyz, inv);
}

/** Lattice matrix (rows) from a, b, c (length) and alpha, beta, gamma (degrees). a is along x, b in the xy plane. */
export function latticeFromParams(p: number[]): Mat3 | null {
  if (p.length < 6 || !p.slice(0, 6).every(Number.isFinite)) return null;
  const [a, b, c] = p;
  const rad = Math.PI / 180;
  const [alpha, beta, gamma] = [p[3] * rad, p[4] * rad, p[5] * rad];
  const cx = c * Math.cos(beta);
  const sinG = Math.sin(gamma);
  if (Math.abs(sinG) < 1e-12) return null;
  const cy = (c * (Math.cos(alpha) - Math.cos(beta) * Math.cos(gamma))) / sinG;
  const czSq = c * c - cx * cx - cy * cy;
  if (czSq <= 0) return null;
  return [
    [a, 0, 0],
    [b * Math.cos(gamma), b * sinG, 0],
    [cx, cy, Math.sqrt(czSq)],
  ];
}

export function latticeParams(m: Mat3) {
  const [va, vb, vc] = m;
  const len = (v: Vec3) => Math.hypot(v[0], v[1], v[2]);
  const dot = (u: Vec3, v: Vec3) => u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
  const [a, b, c] = [len(va), len(vb), len(vc)];
  const angle = (u: Vec3, v: Vec3, lu: number, lv: number) =>
    lu * lv === 0 ? 90 : (Math.acos(Math.max(-1, Math.min(1, dot(u, v) / (lu * lv)))) * 180) / Math.PI;
  return {
    a,
    b,
    c,
    alpha: angle(vb, vc, b, c),
    beta: angle(va, vc, a, c),
    gamma: angle(va, vb, a, b),
    volume: Math.abs(mat3Det(m)),
  };
}

/** Build a MatterViz `Crystal`. Each site needs `abc` or `xyz`; returns null on a singular lattice or bad coordinates. */
export function makeCrystal(matrix: Mat3, rawSites: RawSite[], properties: Record<string, unknown> = {}): Crystal | null {
  if (!isFiniteMat3(matrix) || rawSites.length === 0) return null;
  const inv = mat3Inverse(matrix);
  if (!inv) return null;
  const sites: Site[] = [];
  for (let i = 0; i < rawSites.length; i++) {
    const s = rawSites[i];
    const element = stripSpeciesTag(s.species);
    let abc = s.abc;
    let xyz = s.xyz;
    if (abc && !xyz) xyz = fracToCart(abc, matrix);
    else if (xyz && !abc) abc = cartToFrac(xyz, inv);
    if (!isFiniteVec3(abc) || !isFiniteVec3(xyz) || !element) return null;
    sites.push({
      species: [{ element: element as ElementSymbol, occu: 1 }],
      abc,
      xyz,
      label: s.label ?? `${element}${i + 1}`,
      properties: s.properties ?? {},
    });
  }
  return {
    sites,
    lattice: { matrix, pbc: [true, true, true], ...latticeParams(matrix) },
    properties,
  } as Crystal;
}

const LENGTH_TO_ANG: Record<string, number> = {
  ang: 1,
  a: 1,
  angstrom: 1,
  bohr: BOHR_TO_ANG,
  a0: BOHR_TO_ANG,
  nm: 10,
  m: 1e10,
  cm: 1e8,
};

function lengthFactor(units: string | undefined): number {
  if (!units) return 1;
  return LENGTH_TO_ANG[units.trim().toLowerCase()] ?? 1;
}

function scaleMat(m: Mat3, s: number): Mat3 {
  return m.map((r) => r.map((x) => x * s)) as Mat3;
}

/** `lattice_abc` is parsed as a generic block: rows `[a, b, c]` and `[alpha, beta, gamma]` (or one row of six). */
function latticeFromAbcBlock(block: unknown): Mat3 | null {
  if (!block || typeof block !== 'object') return null;
  const b = block as { units?: string; data?: unknown };
  const flat = Array.isArray(b.data) ? (b.data as unknown[]).flat().filter((x): x is number => typeof x === 'number') : [];
  const f = lengthFactor(b.units);
  const m = latticeFromParams(flat);
  return m ? scaleMat(m, f) : null;
}

/** Convert a parsed `.cell` file into a MatterViz `Crystal` (Å). Needs a lattice and positions. */
export function cellDataToStructure(cell: CellData): Crystal | null {
  if (!cell) return null;
  let matrix: Mat3 | null = null;
  const cart = getKey<{ units?: string; data: unknown }>(cell, 'lattice_cart');
  if (cart && isFiniteMat3(cart.data)) matrix = scaleMat(cart.data, lengthFactor(cart.units));
  else matrix = latticeFromAbcBlock(getKey(cell, 'lattice_abc'));
  if (!matrix) return null;

  const frac = getKey<Array<{ species: string; pos: Vec3 }>>(cell, 'positions_frac');
  if (frac?.length) {
    return makeCrystal(
      matrix,
      frac.map((p) => ({ species: p.species, abc: p.pos })),
    );
  }
  const abs = getKey<Array<{ species: string; pos: Vec3; units?: string }>>(cell, 'positions_abs');
  if (abs?.length) {
    return makeCrystal(
      matrix,
      abs.map((p) => {
        const f = lengthFactor(p.units);
        return { species: p.species, xyz: [p.pos[0] * f, p.pos[1] * f, p.pos[2] * f] as Vec3 };
      }),
    );
  }
  return null;
}

/** Convert a `.geom` / `.md` frame (Bohr, Ha/Bohr) into a `Crystal` in Å with eV/Å forces on `site.properties.force`. */
export function mdGeomFrameToStructure(frame: MdGeomFrame): Crystal | null {
  const h = frame?.lattice_vectors as unknown;
  if (!isFiniteMat3(h) || !frame.ions?.length) return null;
  const matrix = scaleMat(h, BOHR_TO_ANG);
  const sites: RawSite[] = [];
  for (const ion of frame.ions) {
    if (!isFiniteVec3(ion.position)) return null;
    const properties: Record<string, unknown> = {};
    if (isFiniteVec3(ion.force)) {
      properties.force = ion.force.map((x) => x * HA_PER_BOHR_TO_EV_PER_ANG) as Vec3;
    }
    if (ion.species.includes(':')) properties.species_tag = ion.species;
    sites.push({
      species: ion.species,
      xyz: ion.position.map((x) => x * BOHR_TO_ANG) as Vec3,
      label: `${stripSpeciesTag(ion.species)}${ion.index}`,
      properties,
    });
  }
  return makeCrystal(matrix, sites);
}

interface AtomEntryLike {
  species: string;
  index: number;
  value: unknown;
}

function atomsFracFromEntries(entries: AtomEntryLike[] | undefined): RawSite[] | null {
  if (!entries?.length) return null;
  const out: RawSite[] = [];
  for (const e of entries) {
    const v = e.value;
    const pos = isFiniteVec3(v) ? v : isFiniteVec3((v as { pos?: unknown })?.pos) ? (v as { pos: Vec3 }).pos : null;
    if (!pos) return null;
    out.push({ species: e.species, abc: pos, label: `${stripSpeciesTag(e.species)}${e.index}` });
  }
  return out;
}

interface CellInfoLike {
  real_lattice?: unknown;
}

function tryBuild(cell: CellInfoLike | undefined, atoms: AtomEntryLike[] | undefined): Crystal | null {
  if (!cell || !isFiniteMat3(cell.real_lattice)) return null;
  const sites = atomsFracFromEntries(atoms);
  return sites ? makeCrystal(cell.real_lattice, sites) : null;
}

/** Best available structure of a `.castep` run: final configuration, last optimisation step, initial, then step cell/positions. */
export function castepRunToStructure(run: CastepRun): Crystal | null {
  if (!run) return null;
  const opt = run.geom_opt;
  const fin = opt?.final_configuration;
  const fromFinal = tryBuild(fin?.cell, fin?.atoms as AtomEntryLike[] | undefined);
  if (fromFinal) return fromFinal;

  const initCell = run.initial_cell;
  const iters = opt?.iterations ?? [];
  let cell: CellInfoLike | undefined = initCell;
  let atoms: AtomEntryLike[] | undefined = run.initial_positions as AtomEntryLike[] | undefined;
  let lastWithAtoms: Crystal | null = null;
  for (const it of iters) {
    if (it.cell) cell = it.cell;
    if (it.positions?.length) {
      atoms = it.positions as AtomEntryLike[];
      lastWithAtoms = tryBuild(cell, atoms) ?? lastWithAtoms;
    }
  }
  if (lastWithAtoms) return lastWithAtoms;

  return (
    tryBuild(initCell, run.initial_positions as AtomEntryLike[] | undefined) ??
    tryBuild(run.cell, run.positions as AtomEntryLike[] | undefined)
  );
}
