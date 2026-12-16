import type { CastepRun } from 'castep-outputs-wasm';
import type { CastepFormat, ParsedFileEntry, SeedGroup, ViewTab } from './types';

const FORMATS: readonly CastepFormat[] = [
  'castep', 'geom', 'md', 'cell', 'param', 'phonon', 'phonon_dos', 'bands', 'pdos_bin',
  'den_fmt', 'pot_fmt', 'elf_fmt', 'chdiff_fmt', 'cst_esp', 'elastic', 'magres',
  'efield', 'tddft', 'ts', 'hug', 'xrd_sf', 'epme', 'epme_bin', 'err',
];
const FORMAT_SET: ReadonlySet<string> = new Set(FORMATS);

const TAB_ORDER: readonly ViewTab[] = [
  'geom_opt', 'md', 'phonon', 'bands', 'volumetric', 'structure', 'inspector',
];

export interface SampleBundle {
  id: string;
  label: string;
  description: string;
  files: string[];
}

export const SAMPLE_BUNDLES: SampleBundle[] = [
  {
    id: 'si-opt',
    label: 'Si geometry optimisation',
    description: '14-step variable-cell BFGS run with a mid-run oscillation',
    files: ['si-opt.geom'],
  },
  {
    id: 'si2-bands',
    label: 'Si2 bands, PDOS & density',
    description: 'Silicon band structure, s/p orbital projections and 16×16×16 charge density',
    files: ['Si2.bands', 'Si2.pdos_bin', 'Si2.den_fmt', 'Si2.cell', 'Si2.param', 'Si2.castep'],
  },
  {
    id: 'feo-bands',
    label: 'FeO spin-polarised bands & DOS',
    description: 'Spin-polarised band structure, Fe/O orbital projections and k-mesh DOS',
    files: ['FeO.bands', 'FeO-dos.bands', 'FeO.pdos_bin', 'FeO.cell', 'FeO.param', 'FeO.castep'],
  },
  {
    id: 'graphite-bands',
    label: 'Graphite bands & density',
    description: 'Band structure and 15×15×45 charge density',
    files: ['graphite.bands', 'graphite.den_fmt', 'graphite.cell', 'graphite.castep'],
  },
  {
    id: 'hbn-phonon',
    label: 'h-BN Γ-point phonons',
    description: 'IR intensities and 3D mode eigenvectors',
    files: ['h-BN.phonon', 'h-BN.cell', 'h-BN.param', 'h-BN.castep'],
  },
  {
    id: 'test-phonon',
    label: 'Phonon dispersion & DOS',
    description: 'Multi-q-point dispersion, eigenvectors and DOS',
    files: ['test.phonon', 'test.phonon_dos'],
  },
  {
    id: 'si8-md',
    label: 'Si8 molecular dynamics',
    description: 'MD trajectory and run log',
    files: ['si8-md.md', 'si8-md.castep'],
  },
];

export const sampleUrl = (file: string): string => `${import.meta.env.BASE_URL}samples/${file}`;

export function extractSeedAndExt(filename: string): { seed: string; ext: string } {
  const dot = filename.lastIndexOf('.');
  if (dot <= 0) return { seed: filename, ext: '' };
  let seed = filename.slice(0, dot);
  const ext = filename.slice(dot + 1).toLowerCase();
  if ((ext === 'bands' || ext === 'pdos_bin') && /[-_]dos$/i.test(seed)) {
    seed = seed.replace(/[-_]dos$/i, '');
  } else if (ext === 'cell' && /-out$/i.test(seed)) {
    seed = seed.replace(/-out$/i, '');
  }
  return { seed, ext };
}

export function detectFormat(filename: string): CastepFormat | 'unknown' {
  const { ext } = extractSeedAndExt(filename);
  return FORMAT_SET.has(ext) ? (ext as CastepFormat) : 'unknown';
}

export function groupBySeed(entries: ParsedFileEntry[]): SeedGroup[] {
  const groups = new Map<string, ParsedFileEntry[]>();
  for (const entry of entries) {
    const files = groups.get(entry.seed);
    if (files) files.push(entry);
    else groups.set(entry.seed, [entry]);
  }
  return [...groups].map(([seed, files]) => ({ seed, files }));
}

function castepRuns(entry: ParsedFileEntry): CastepRun[] {
  return Array.isArray(entry.parsed) ? (entry.parsed as CastepRun[]) : [];
}

export function availableTabsForSeed(group: SeedGroup): ViewTab[] {
  const tabs = new Set<ViewTab>();
  for (const file of group.files) {
    const { format } = file;
    if (format === 'geom') tabs.add('geom_opt');
    if (format === 'md') tabs.add('md');
    if (format === 'phonon' || format === 'phonon_dos') tabs.add('phonon');
    if (format === 'bands') tabs.add('bands');
    if (format.endsWith('_fmt')) tabs.add('volumetric');
    if (format === 'cell') tabs.add('structure');
    if (format === 'castep') {
      const runs = castepRuns(file);
      if (runs.some((run) => run.geom_opt !== undefined)) tabs.add('geom_opt');
      if (runs.some((run) => (run.md?.length ?? 0) > 0)) tabs.add('md');
      tabs.add('structure');
    }
  }
  tabs.add('inspector');
  return TAB_ORDER.filter((tab) => tabs.has(tab));
}
