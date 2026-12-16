import type { BandsData, PdosBinDataJs } from 'castep-outputs-wasm';
import type { BaseBandStructure, Branch, ElectronicBandStructure, ElectronicDos, QPoint } from 'matterviz/spectral';
import type { Crystal } from 'matterviz/structure';
import type { ParsedFileEntry } from '../types';
import { stripSpeciesTag } from './structure';
import { BOHR_TO_ANG, HARTREE_TO_EV } from './units';
import type { Mat3, Vec3 } from './units';

export interface KPath {
  qpoints: QPoint[];
  branches: Branch[];
  labels_dict: Record<string, Vec3>;
  distance: number[];
  recip_lattice?: Mat3;
  /** True when the points do not form a path (e.g. an SCF grid); a single unlabelled branch is returned. */
  isMesh: boolean;
}

export interface BandEdgeInfo {
  energyEv: number;
  bandIdx: number;
  kIdx: number;
  spin?: 'up' | 'down';
}

export interface BandGapInfo {
  gapEv: number;
  vbm: BandEdgeInfo;
  cbm: BandEdgeInfo;
  isDirect: boolean;
}

export interface BandsSummary {
  fermiEnergyEv?: number;
  /** One per spin channel when the file lists several. */
  fermiEnergiesEv: number[];
  /** Gap in eV from the Fermi level (or electron count), `0` for a metal, `null` if undetermined. */
  bandGapEv: number | null;
  bandGap: BandGapInfo | null;
  isMetal: boolean | null;
  spinPolarized: boolean;
  nKpoints: number;
  nBands: number;
  nElectrons?: number;
}

export interface BandsForMatterviz {
  /** Pass as `band_structs={{ CASTEP: bandStructure }}` to `Bands`. */
  bandStructure: ElectronicBandStructure;
  bandStructs: Record<string, BaseBandStructure>;
  /** Fermi level in eV (mean over channels); pass as `fermi_level`. */
  fermiLevel?: number;
  summary: BandsSummary;
  /** True when the k-points form a mesh (e.g. an SCF grid) rather than a band path. */
  isMesh: boolean;
}

const sub = (a: Vec3, b: Vec3): Vec3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const cross = (a: Vec3, b: Vec3): Vec3 => [
  a[1] * b[2] - a[2] * b[1],
  a[2] * b[0] - a[0] * b[2],
  a[0] * b[1] - a[1] * b[0],
];
const dot = (a: Vec3, b: Vec3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const norm = (a: Vec3) => Math.hypot(a[0], a[1], a[2]);

/** Reciprocal lattice rows including the 2π factor. */
export function reciprocalLattice(m: Mat3): Mat3 | null {
  const vol = dot(m[0], cross(m[1], m[2]));
  if (!Number.isFinite(vol) || Math.abs(vol) < 1e-12) return null;
  const f = (2 * Math.PI) / vol;
  const scale = (v: Vec3): Vec3 => [v[0] * f, v[1] * f, v[2] * f];
  return [scale(cross(m[1], m[2])), scale(cross(m[2], m[0])), scale(cross(m[0], m[1]))];
}

function toCart(k: Vec3, recip: Mat3 | null): Vec3 {
  if (!recip) return k;
  return [
    k[0] * recip[0][0] + k[1] * recip[1][0] + k[2] * recip[2][0],
    k[0] * recip[0][1] + k[1] * recip[1][1] + k[2] * recip[2][1],
    k[0] * recip[0][2] + k[1] * recip[1][2] + k[2] * recip[2][2],
  ];
}

function fracText(x: number): string {
  for (const den of [1, 2, 3, 4, 6, 8]) {
    const num = Math.round(x * den);
    if (Math.abs(x - num / den) < 1e-4) return den === 1 ? `${num}` : `${num}/${den}`;
  }
  return x.toFixed(3);
}

export interface CellKpointLabel {
  label: string;
  coord: Vec3;
}

const COMMENT_CHARS = '!#;';
const LABEL_MATCH_TOL = 1e-4;

function normaliseLabel(raw: string): string {
  const label = raw.trim().replace(/^[!#;]+/, '').trim();
  return /^(g|gamma|Γ)$/i.test(label) ? 'GAMMA' : label;
}

/**
 * Read high-symmetry k-point labels from the raw text of a `.cell` file, mirroring `sumo`'s
 * `labels_from_cell`. The cell parser drops comments, so the labels (`0 0 0 ! G`) must come from the
 * source text. `phonon` selects `phonon_kpoint(s)_path|list` instead of `bs_` / `spectral_kpoint(s)_path|list`.
 * `Γ` written as `g` or `gamma` becomes `GAMMA`.
 */
export function extractKpointLabelsFromCellText(text: string, phonon = false): CellKpointLabel[] {
  const prefix = phonon ? 'phonon' : '(?:bs|spectral)';
  const block = new RegExp(`%block\\s+${prefix}_kpoints?_(?:path|list)\\b([\\s\\S]*?)%endblock`, 'i').exec(text);
  if (!block) return [];

  const out: CellKpointLabel[] = [];
  for (const rawLine of block[1].split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || COMMENT_CHARS.includes(line[0]) || /^break\b/i.test(line)) continue;

    const commentAt = [...line].findIndex((c) => COMMENT_CHARS.includes(c));
    const data = commentAt >= 0 ? line.slice(0, commentAt) : line;
    const comment = commentAt >= 0 ? line.slice(commentAt) : '';
    const tokens = data.split(/[\s,]+/).filter(Boolean);
    if (tokens.length < 3) continue;
    const coord = tokens.slice(0, 3).map(Number);
    if (!coord.every(Number.isFinite)) continue;

    let raw = comment.replace(/^[!#;]+/, '').trim().split(/\s+/)[0] ?? '';
    // Without a comment, a trailing non-numeric token is the label; a numeric one is a list weight.
    if (!raw && tokens.length > 3) {
      const last = tokens[tokens.length - 1];
      if (!Number.isFinite(Number(last))) raw = last;
    }
    const label = normaliseLabel(raw);
    if (label) out.push({ label, coord: coord as Vec3 });
  }
  return out;
}

/** Labels from the first `.cell` file of a seed that still holds its raw text, or `undefined`. */
export function cellLabelsFromFiles(files: ParsedFileEntry[], phonon = false): CellKpointLabel[] | undefined {
  const cellFile = files.find((f) => f.format === 'cell' && f.rawBuffer);
  if (!cellFile?.rawBuffer) return undefined;
  return extractKpointLabelsFromCellText(new TextDecoder().decode(cellFile.rawBuffer), phonon);
}

/** Largest fractional-coordinate difference, optionally ignoring whole reciprocal-lattice translations. */
function kDistance(a: Vec3, b: Vec3, periodic: boolean): number {
  let d = 0;
  for (let i = 0; i < 3; i++) {
    let x = a[i] - b[i];
    if (periodic) x -= Math.round(x);
    d = Math.max(d, Math.abs(x));
  }
  return d;
}

function matchCellLabel(k: Vec3, cellLabels: CellKpointLabel[] | undefined): string | null {
  if (!cellLabels?.length) return null;
  for (const periodic of [false, true]) {
    let best: CellKpointLabel | null = null;
    let bestD = LABEL_MATCH_TOL;
    for (const c of cellLabels) {
      const d = kDistance(k, c.coord, periodic);
      if (d < bestD) {
        best = c;
        bestD = d;
      }
    }
    if (best) return best.label;
  }
  return null;
}

export function kLabel(k: Vec3): string {
  if (k.every((x) => Math.abs(x) < 1e-6)) return 'GAMMA';
  return k.map(fracText).join(',');
}

/**
 * Derive path distances, branches and labels from an ordered list of fractional k/q-points.
 * Direction changes split the path (corner points are shared by both branches); large jumps start a
 * new, disconnected branch. A point cloud with no path structure (e.g. an SCF grid) gives one branch.
 * `lattice` is the real-space lattice (any length unit) used to measure distances in reciprocal space.
 * `cellLabels` (see `extractKpointLabelsFromCellText`) name the points they coincide with; other
 * path corners fall back to `kLabel`.
 */
export function buildKPath(kpts: Vec3[], lattice?: Mat3 | null, cellLabels?: CellKpointLabel[]): KPath {
  const n = kpts.length;
  const recip = lattice ? reciprocalLattice(lattice) : null;
  const cart = kpts.map((k) => toCart(k, recip));
  const steps = Array.from({ length: Math.max(0, n - 1) }, (_, i) => norm(sub(cart[i + 1], cart[i])));
  const positive = steps.filter((s) => s > 1e-9).sort((a, b) => a - b);
  const median = positive.length ? positive[Math.floor(positive.length / 2)] : 0;
  const isJump = (i: number) => median > 0 && steps[i] > 5 * median;

  const breaks: Array<{ idx: number; kind: 'corner' | 'jump' }> = [];
  for (let i = 1; i < n - 1; i++) {
    if (isJump(i - 1) || isJump(i)) continue;
    const d0 = sub(cart[i], cart[i - 1]);
    const d1 = sub(cart[i + 1], cart[i]);
    const [l0, l1] = [norm(d0), norm(d1)];
    if (l0 < 1e-9 || l1 < 1e-9) continue;
    const cosT = dot(d0, d1) / (l0 * l1);
    if (cosT < 1 - 2e-3) breaks.push({ idx: i, kind: 'corner' });
  }
  for (let i = 0; i < n - 1; i++) if (isJump(i)) breaks.push({ idx: i, kind: 'jump' });
  breaks.sort((a, b) => a.idx - b.idx);

  const segments: Array<[number, number]> = [];
  let start = 0;
  for (const b of breaks) {
    if (b.kind === 'corner') {
      segments.push([start, b.idx]);
      start = b.idx;
    } else {
      segments.push([start, b.idx]);
      start = b.idx + 1;
    }
  }
  segments.push([start, n - 1]);
  let kept = segments.filter(([s, e]) => e > s);

  const isMesh = n > 2 && kept.length > Math.max(4, n / 2);
  if (isMesh || kept.length === 0) kept = [[0, Math.max(0, n - 1)]];

  const distance: number[] = [];
  let acc = 0;
  for (let i = 0; i < n; i++) {
    if (i > 0 && (isMesh || !isJump(i - 1))) acc += steps[i - 1];
    distance.push(acc);
  }

  const labels: Record<number, string> = {};
  if (!isMesh) {
    const labelAt = (i: number) => matchCellLabel(kpts[i], cellLabels) ?? kLabel(kpts[i]);
    for (const [s, e] of kept) {
      labels[s] = labelAt(s);
      labels[e] = labelAt(e);
    }
    if (cellLabels?.length) {
      for (let i = 0; i < n; i++) {
        const label = matchCellLabel(kpts[i], cellLabels);
        if (label && labels[i] === undefined) labels[i] = label;
      }
    }
  }
  const labels_dict: Record<string, Vec3> = {};
  const qpoints: QPoint[] = kpts.map((k, i) => {
    const label = labels[i] ?? null;
    if (label) labels_dict[label] = k;
    return { label, frac_coords: k, distance: distance[i] };
  });
  const branches: Branch[] = kept.map(([s, e]) => ({
    start_index: s,
    end_index: e,
    name: labels[s] && labels[e] ? `${labels[s]}-${labels[e]}` : `${s}-${e}`,
  }));
  return { qpoints, branches, labels_dict, distance, recip_lattice: recip ?? undefined, isMesh };
}

const EDGE_TOL_EV = 1e-3;

interface Channel {
  bands: number[][];
  fermi?: number;
  spin?: 'up' | 'down';
}

function channelEdges(ch: Channel, nElectrons?: number, spinDegeneracy = 2) {
  const nb = ch.bands.length;
  const nk = nb ? ch.bands[0].length : 0;
  if (!nb || !nk) return null;
  let nValence: number;
  // For non-spin-polarized runs with an integer electron count, prefer electron counting:
  // CASTEP's SCF-mesh Fermi energy often sits slightly below the Γ VBM on a band-path run.
  const exactValence =
    spinDegeneracy === 2 &&
    nElectrons !== undefined &&
    Math.abs(nElectrons / spinDegeneracy - Math.round(nElectrons / spinDegeneracy)) < 1e-3
      ? Math.round(nElectrons / spinDegeneracy)
      : null;

  if (exactValence !== null && exactValence > 0 && exactValence < nb) {
    nValence = exactValence;
  } else if (ch.fermi !== undefined) {
    // A band straddling E_F means partial filling: metal.
    nValence = 0;
    for (let b = 0; b < nb; b++) {
      const lo = Math.min(...ch.bands[b]);
      const hi = Math.max(...ch.bands[b]);
      if (lo < ch.fermi - EDGE_TOL_EV && hi > ch.fermi + EDGE_TOL_EV) return { metal: true as const };
      if (hi <= ch.fermi + EDGE_TOL_EV) nValence = b + 1;
    }
  } else if (nElectrons !== undefined) {
    nValence = Math.round(nElectrons / spinDegeneracy);
  } else {
    return null;
  }
  if (nValence <= 0 || nValence >= nb) return null;
  const vbm = ch.bands[nValence - 1];
  const cbm = ch.bands[nValence];
  let [vk, ck] = [0, 0];
  for (let k = 1; k < nk; k++) {
    if (vbm[k] > vbm[vk]) vk = k;
    if (cbm[k] < cbm[ck]) ck = k;
  }
  return {
    metal: false as const,
    vbm: { energyEv: vbm[vk], bandIdx: nValence - 1, kIdx: vk, spin: ch.spin },
    cbm: { energyEv: cbm[ck], bandIdx: nValence, kIdx: ck, spin: ch.spin },
  };
}

function estimateGap(
  channels: Channel[],
  nElectrons: number | undefined,
): { gap: BandGapInfo | null; isMetal: boolean | null } {
  const degeneracy = channels.length === 1 ? 2 : 1;
  const edges = channels.map((c) => channelEdges(c, nElectrons, degeneracy));
  if (edges.some((e) => e && e.metal)) return { gap: null, isMetal: true };
  if (edges.some((e) => e === null)) return { gap: null, isMetal: null };
  let vbm: BandEdgeInfo | null = null;
  let cbm: BandEdgeInfo | null = null;
  for (const e of edges) {
    if (!e || e.metal) continue;
    if (!vbm || e.vbm.energyEv > vbm.energyEv) vbm = e.vbm;
    if (!cbm || e.cbm.energyEv < cbm.energyEv) cbm = e.cbm;
  }
  if (!vbm || !cbm) return { gap: null, isMetal: null };
  const gapEv = cbm.energyEv - vbm.energyEv;
  if (gapEv <= EDGE_TOL_EV) return { gap: null, isMetal: true };
  return { gap: { gapEv, vbm, cbm, isDirect: vbm.kIdx === cbm.kIdx }, isMetal: false };
}

/** File position of each k-point when `n` of them were dealt round-robin to `procs` MPI ranks and listed rank by rank. */
function roundRobinPositions(n: number, procs: number): number[] {
  const fileOrder: number[] = [];
  for (let rank = 0; rank < procs; rank++) for (let k = rank; k < n; k += procs) fileOrder.push(k);
  const position = new Array<number>(n);
  fileOrder.forEach((k, pos) => (position[k] = pos));
  return position;
}

function polylineLength(points: Vec3[], order: number[]): number {
  let total = 0;
  for (let i = 1; i < order.length; i++) total += norm(sub(points[order[i]], points[order[i - 1]]));
  return total;
}

/**
 * Parallel CASTEP runs write `.bands` k-points rank by rank (`1, 5, 9, …, 2, 6, …` on four ranks) and
 * the parser keeps file order. Undo that by finding the rank count whose reordering gives a much
 * shorter k-path than file order; files already in path order, and meshes, are left alone.
 */
function pathOrder(kpts: Vec3[]): number[] {
  const n = kpts.length;
  const identity = Array.from({ length: n }, (_, i) => i);
  if (n < 6) return identity;
  const baseline = polylineLength(kpts, identity);
  let best = identity;
  let bestLength = baseline * 0.7;
  for (let procs = 2; procs <= Math.floor(n / 2); procs++) {
    const position = roundRobinPositions(n, procs);
    const length = polylineLength(kpts, position);
    if (length < bestLength) {
      best = position;
      bestLength = length;
    }
  }
  return best;
}

/** The `.bands` k-points that carry eigenvalues in path order; these are the columns of the plotted bands. */
function usableBandKpoints(bands: BandsData) {
  const kpoints = (bands.bands ?? []).filter((k) => (k.spin_comp ? k.band_up && k.band_down : k.band));
  return pathOrder(kpoints.map((k) => k.qpt as Vec3)).map((pos) => kpoints[pos]);
}

/** Convert a parsed `.bands` file (Hartree) to MatterViz electronic band structure data (eV). */
export function bandsDataToMatterviz(bands: BandsData, cellLabels?: CellKpointLabel[]): BandsForMatterviz {
  const kpoints = usableBandKpoints(bands);
  const spinPolarized = kpoints.some((k) => k.spin_comp) || (bands.spin_components ?? 1) > 1;

  const kfrac = kpoints.map((k) => k.qpt as Vec3);
  const unitCell = bands.unit_cell as Mat3 | undefined;
  const lattice = unitCell
    ? (unitCell.map((r) => r.map((x) => x * BOHR_TO_ANG)) as Mat3)
    : null;
  const path = buildKPath(kfrac, lattice, cellLabels);

  const toBands = (pick: (k: (typeof kpoints)[number]) => number[] | undefined): number[][] => {
    const nb = Math.min(...kpoints.map((k) => pick(k)?.length ?? 0));
    if (!kpoints.length || !Number.isFinite(nb)) return [];
    return Array.from({ length: nb }, (_, b) => kpoints.map((k) => (pick(k) as number[])[b] * HARTREE_TO_EV));
  };

  const up = spinPolarized ? toBands((k) => (k.spin_comp ? k.band_up : k.band)) : toBands((k) => k.band);
  const down = spinPolarized ? toBands((k) => (k.spin_comp ? k.band_down : undefined)) : [];

  const fermiEnergiesEv = (bands.fermi_energy ?? []).map((e) => e * HARTREE_TO_EV);
  const fermiMean = fermiEnergiesEv.length
    ? fermiEnergiesEv.reduce((s, x) => s + x, 0) / fermiEnergiesEv.length
    : undefined;

  const channels: Channel[] = [{ bands: up, fermi: fermiEnergiesEv[0], spin: spinPolarized ? 'up' : undefined }];
  if (spinPolarized && down.length) {
    channels.push({ bands: down, fermi: fermiEnergiesEv[1] ?? fermiEnergiesEv[0], spin: 'down' });
  }
  const { gap, isMetal } = estimateGap(channels, bands.electrons);

  const bandStructure: ElectronicBandStructure = {
    type: 'electronic',
    efermi: fermiMean,
    qpoints: path.qpoints,
    recip_lattice: path.recip_lattice,
    branches: path.branches,
    labels_dict: path.labels_dict,
    distance: path.distance,
    nb_bands: up.length,
    bands: up,
    ...(spinPolarized && down.length ? { spin_down_bands: down } : {}),
  };

  return {
    bandStructure,
    bandStructs: { CASTEP: bandStructure },
    fermiLevel: fermiMean,
    isMesh: path.isMesh,
    summary: {
      fermiEnergyEv: fermiMean,
      fermiEnergiesEv,
      bandGapEv: isMetal ? 0 : gap ? gap.gapEv : null,
      bandGap: gap,
      isMetal,
      spinPolarized,
      nKpoints: kpoints.length,
      nBands: up.length,
      nElectrons: bands.electrons,
    },
  };
}

const ELEMENT_SYMBOLS = (
  'H He Li Be B C N O F Ne Na Mg Al Si P S Cl Ar K Ca Sc Ti V Cr Mn Fe Co Ni Cu Zn Ga Ge As Se Br Kr ' +
  'Rb Sr Y Zr Nb Mo Tc Ru Rh Pd Ag Cd In Sn Sb Te I Xe Cs Ba La Ce Pr Nd Pm Sm Eu Gd Tb Dy Ho Er Tm Yb Lu ' +
  'Hf Ta W Re Os Ir Pt Au Hg Tl Pb Bi Po At Rn Fr Ra Ac Th Pa U Np Pu Am Cm Bk Cf Es Fm Md No Lr ' +
  'Rf Db Sg Bh Hs Mt Ds Rg Cn Nh Fl Mc Lv Ts Og'
).split(' ');
const ATOMIC_NUMBER = new Map(ELEMENT_SYMBOLS.map((symbol, i) => [symbol, i + 1]));

const ORBITAL_BY_AM = ['s', 'p', 'd', 'f'] as const;

export interface ProjectionOption {
  id: string;
  label: string;
  species?: string;
  orbital?: 's' | 'p' | 'd' | 'f';
}

export interface PdosProjections {
  options: ProjectionOption[];
  /** Summed projection weights `[band_idx][kpt_idx]`, aligned with the `.bands` k-points MatterViz plots. */
  getWidths(optionId: string, spinIdx?: number): number[][];
}

/** CASTEP orders `.pdos_bin` species by ascending atomic number; unavailable without a structure. */
function speciesNames(pdos: PdosBinDataJs, structure?: Crystal | null): string[] {
  const nSpecies = pdos.species.reduce((m, s) => Math.max(m, s), 0);
  const elements = new Set<string>();
  for (const site of structure?.sites ?? []) {
    const element = site.species[0]?.element;
    if (element) elements.add(stripSpeciesTag(element));
  }
  const ordered = [...elements].sort((a, b) => (ATOMIC_NUMBER.get(a) ?? 999) - (ATOMIC_NUMBER.get(b) ?? 999));
  if (ordered.length === nSpecies && ordered.every((e) => ATOMIC_NUMBER.has(e))) return ordered;
  return Array.from({ length: nSpecies }, (_, i) => `Species ${i + 1}`);
}

/** Pair each plotted `.bands` k-point with a `.pdos_bin` k-point; `-1` where none coincides. */
function matchPdosKpoints(bandK: Vec3[], pdosK: Vec3[]): number[] {
  const used = new Set<number>();
  return bandK.map((k) => {
    for (const periodic of [false, true]) {
      const candidates = pdosK
        .map((p, i) => ({ i, d: kDistance(k, p as Vec3, periodic) }))
        .filter((c) => c.d < LABEL_MATCH_TOL);
      if (!candidates.length) continue;
      const pick = candidates.find((c) => !used.has(c.i)) ?? candidates.reduce((a, b) => (b.d < a.d ? b : a));
      used.add(pick.i);
      return pick.i;
    }
    return -1;
  });
}

/**
 * Orbital projections for fat bands: `.pdos_bin` weights re-indexed onto the `.bands` k-points.
 * `structure` supplies the element names; without it species are called `Species 1`, `Species 2`, …
 */
export function buildPdosProjections(
  bands: BandsData,
  pdos: PdosBinDataJs,
  structure?: Crystal | null,
): PdosProjections {
  const names = speciesNames(pdos, structure);
  const bandK = usableBandKpoints(bands).map((k) => k.qpt as Vec3);
  const kMap = matchPdosKpoints(bandK, pdos.kpoints as Vec3[]);
  const nBands = pdos.max_eigenvalues;
  const nOrb = pdos.num_popn_orb;

  const options: ProjectionOption[] = [];
  const orbitalsOf = new Map<string, number[]>();
  for (let sp = 1; sp <= names.length; sp++) {
    const species = names[sp - 1];
    const ofSpecies = Array.from({ length: nOrb }, (_, o) => o).filter((o) => pdos.species[o] === sp);
    if (!ofSpecies.length) continue;
    options.push({ id: species, label: species, species });
    orbitalsOf.set(species, ofSpecies);
    for (let am = 0; am < ORBITAL_BY_AM.length; am++) {
      const ofAm = ofSpecies.filter((o) => pdos.am_channel[o] === am);
      if (!ofAm.length) continue;
      const orbital = ORBITAL_BY_AM[am];
      const id = `${species} ${orbital}`;
      options.push({ id, label: id, species, orbital });
      orbitalsOf.set(id, ofAm);
    }
  }

  const getWidths = (optionId: string, spinIdx = 0): number[][] => {
    const orbitals = orbitalsOf.get(optionId) ?? [];
    const spin = Math.min(Math.max(spinIdx, 0), Math.max(pdos.num_spins - 1, 0));
    return Array.from({ length: nBands }, (_, b) =>
      kMap.map((ip) => {
        if (ip < 0) return 0;
        if (b >= (pdos.num_eigenvalues[ip * pdos.num_spins + spin] ?? nBands)) return 0;
        const base = ((ip * pdos.num_spins + spin) * nBands + b) * nOrb;
        let sum = 0;
        for (const o of orbitals) sum += pdos.weights[base + o];
        return Number.isFinite(sum) ? sum : 0;
      }),
    );
  };

  return { options, getWidths };
}

export interface ElectronicDosResult {
  total: ElectronicDos;
  /** Projected DOS keyed by `projectionDosKey` (e.g. 'Fe', 'Fe:d', 'O:p'). */
  projected: Record<string, ElectronicDos>;
  /** Species-level projected DOS keyed by element symbol (e.g. 'Fe', 'O'). */
  bySpecies: Record<string, ElectronicDos>;
}

/** Key of a projection in `ElectronicDosResult.projected`: `Fe` for a species, `Fe:d` for an orbital. */
export function projectionDosKey(option: ProjectionOption): string {
  return option.species && option.orbital ? `${option.species}:${option.orbital}` : option.id;
}

/**
 * Electronic DOS from `.bands` eigenvalues, tent-binned (linear split between the two nearest grid
 * points) onto a uniform grid in eV so MatterViz's Gaussian `sigma` smearing gives smooth curves.
 * With `pdos`, projected DOS on the same grid weights each state by its orbital projection.
 */
export function computeElectronicDos(
  bands: BandsData,
  pdos?: PdosBinDataJs | null,
  structure?: Crystal | null,
  nGrid = 500,
): ElectronicDosResult {
  const kpoints = usableBandKpoints(bands);
  const spinPolarized = kpoints.some((k) => k.spin_comp) || (bands.spin_components ?? 1) > 1;
  const nk = kpoints.length;

  const rawWeights = kpoints.map((k) => (Number.isFinite(k.weight) && k.weight > 0 ? k.weight : 0));
  const weightSum = rawWeights.reduce((a, b) => a + b, 0);
  const kWeights = weightSum > 0 ? rawWeights.map((w) => w / weightSum) : rawWeights.map(() => 1 / Math.max(nk, 1));

  const channels: number[][][] = []; // [spin][kpt] -> eigenvalues in eV
  const pick = (k: (typeof kpoints)[number], spin: number) =>
    (spinPolarized ? (spin === 0 ? (k.spin_comp ? k.band_up : k.band) : k.band_down) : k.band) ?? [];
  for (let spin = 0; spin < (spinPolarized ? 2 : 1); spin++) {
    channels.push(kpoints.map((k) => pick(k, spin).map((e) => e * HARTREE_TO_EV)));
  }

  let minE = Infinity;
  let maxE = -Infinity;
  for (const ch of channels) {
    for (const eigs of ch) {
      for (const e of eigs) {
        if (e < minE) minE = e;
        if (e > maxE) maxE = e;
      }
    }
  }
  if (!Number.isFinite(minE)) [minE, maxE] = [0, 0];

  const e0 = minE - 0.5;
  const n = Math.max(2, Math.floor(nGrid));
  const dE = (maxE + 0.5 - e0) / (n - 1);
  const energies = Array.from({ length: n }, (_, i) => e0 + i * dE);

  const fermiEnergiesEv = (bands.fermi_energy ?? []).map((e) => e * HARTREE_TO_EV);
  const efermi = fermiEnergiesEv.length
    ? fermiEnergiesEv.reduce((s, x) => s + x, 0) / fermiEnergiesEv.length
    : undefined;

  const degeneracy = spinPolarized ? 1 : 2;
  const makeDos = (up: Float64Array, down?: Float64Array): ElectronicDos => ({
    type: 'electronic',
    energy_unit: 'eV',
    energies,
    densities: Array.from(up),
    ...(down ? { spin_down_densities: Array.from(down) } : {}),
    spin_polarized: spinPolarized,
    efermi,
  });

  const projections = pdos ? buildPdosProjections(bands, pdos, structure) : null;
  const hasDownPdos = spinPolarized && (pdos?.num_spins ?? 1) > 1;
  const series = (projections?.options ?? []).map((option) => ({
    option,
    widths: [0, 1].map((spin) => (spin === 0 || hasDownPdos ? projections!.getWidths(option.id, spin) : null)),
    up: new Float64Array(n),
    down: new Float64Array(n),
  }));
  const totalUp = new Float64Array(n);
  const totalDown = new Float64Array(n);

  channels.forEach((ch, spin) => {
    const target = spin === 0 ? totalUp : totalDown;
    ch.forEach((eigs, ik) => {
      const factor = (kWeights[ik] * degeneracy) / dE;
      eigs.forEach((e, ib) => {
        const pos = (e - e0) / dE;
        const i = Math.min(Math.max(Math.floor(pos), 0), n - 2);
        const t = Math.min(Math.max(pos - i, 0), 1);
        target[i] += factor * (1 - t);
        target[i + 1] += factor * t;
        for (const sr of series) {
          const w = sr.widths[spin]?.[ib]?.[ik] ?? 0;
          if (!w) continue;
          const out = spin === 0 ? sr.up : sr.down;
          out[i] += factor * (1 - t) * w;
          out[i + 1] += factor * t * w;
        }
      });
    });
  });

  const projected: Record<string, ElectronicDos> = {};
  const bySpecies: Record<string, ElectronicDos> = {};
  for (const sr of series) {
    const dos = makeDos(sr.up, spinPolarized ? sr.down : undefined);
    projected[projectionDosKey(sr.option)] = dos;
    if (!sr.option.orbital && sr.option.species) bySpecies[sr.option.species] = dos;
  }

  return {
    total: makeDos(totalUp, spinPolarized ? totalDown : undefined),
    projected,
    bySpecies,
  };
}
