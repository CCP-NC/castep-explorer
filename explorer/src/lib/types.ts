export type CastepFormat =
  | 'castep'
  | 'geom'
  | 'md'
  | 'cell'
  | 'param'
  | 'phonon'
  | 'phonon_dos'
  | 'bands'
  | 'pdos_bin'
  | 'den_fmt'
  | 'pot_fmt'
  | 'elf_fmt'
  | 'chdiff_fmt'
  | 'cst_esp'
  | 'elastic'
  | 'magres'
  | 'efield'
  | 'tddft'
  | 'ts'
  | 'hug'
  | 'xrd_sf'
  | 'epme'
  | 'epme_bin'
  | 'err';

export interface ParsedFileEntry {
  id: string;
  filename: string;
  seed: string;
  ext: string;
  format: CastepFormat | 'unknown';
  sizeBytes: number;
  status: 'parsing' | 'ready' | 'error';
  progress?: { frames: number };
  parsed?: any;
  warnings: Array<{ line?: number; message: string; severity?: string }>;
  error?: string;
  rawBuffer?: ArrayBuffer;
  fullScfLoaded?: boolean;
}

export interface SeedGroup {
  seed: string;
  files: ParsedFileEntry[];
}

export type ViewTab = 'geom_opt' | 'md' | 'phonon' | 'bands' | 'volumetric' | 'structure' | 'inspector';
