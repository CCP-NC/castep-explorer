import fs from 'node:fs'
import path from 'node:path'
import { beforeAll, describe, expect, it } from 'vitest'
import init, { parseAuto } from 'castep-outputs-wasm'
import {
  bandsDataToMatterviz,
  buildPdosProjections,
  computeElectronicDos,
  extractKpointLabelsFromCellText,
} from './bands'
import { phononDataToMatterviz } from './phonon'
import { gridDataToScalarGrid } from './volumetric'
import { cellDataToStructure } from './structure'

const SAMPLES = path.resolve(__dirname, '../../../public/samples')

function loadSample(name: string) {
  const bytes = fs.readFileSync(path.join(SAMPLES, name))
  return parseAuto(name, new Uint8Array(bytes))
}

describe('real CASTEP sample parsing & MatterViz adapters', () => {
  beforeAll(async () => {
    await init()
  })

  it('adapts FeO spin-polarized bands cleanly', () => {
    const out = loadSample('FeO.bands')
    expect(out.warnings).toHaveLength(0)
    const adapted = bandsDataToMatterviz(out.data.data as any)
    expect(adapted.summary.spinPolarized).toBe(true)
    expect(adapted.summary.nKpoints).toBeGreaterThan(20)
    expect(adapted.bandStructure.branches.length).toBeGreaterThan(0)
  })

  it('adapts Si2 bands and real z-fastest Si2.den_fmt with 0 warnings', () => {
    const bandsOut = loadSample('Si2.bands')
    expect(bandsOut.warnings).toHaveLength(0)
    const bands = bandsDataToMatterviz(bandsOut.data.data as any)
    expect(bands.summary.nKpoints).toBeGreaterThan(10)
    expect(bands.summary.bandGapEv).toBeGreaterThan(0.2)

    const cellOut = loadSample('Si2.cell')
    const structure = cellDataToStructure(cellOut.data.data as any)
    expect(structure?.sites.length).toBe(2)

    const denOut = loadSample('Si2.den_fmt')
    expect(denOut.warnings).toHaveLength(0)
    const vol = gridDataToScalarGrid(denOut.data.data as any, 0, structure)
    expect(vol.truncated).toBe(false)
    expect(vol.grid.dims).toEqual([16, 16, 16])
    expect(vol.grid.values.length).toBe(4096)
  })

  it('adapts graphite bands and x-fastest graphite.den_fmt with 0 warnings', () => {
    const bandsOut = loadSample('graphite.bands')
    expect(bandsOut.warnings).toHaveLength(0)
    const bands = bandsDataToMatterviz(bandsOut.data.data as any)
    expect(bands.bandStructure.branches.length).toBeGreaterThan(0)

    const denOut = loadSample('graphite.den_fmt')
    expect(denOut.warnings).toHaveLength(0)
    const vol = gridDataToScalarGrid(denOut.data.data as any, 0)
    expect(vol.truncated).toBe(false)
    expect(vol.grid.dims).toEqual([15, 15, 45])
    expect(vol.grid.values.length).toBe(10125)
  })

  it('adapts MgO, Diamond, Si and Al phonon dispersions with 0 warnings', () => {
    for (const [name, ions, branches] of [
      ['MgO', 2, 6],
      ['Diamond', 2, 6],
      ['Si', 2, 6],
      ['Al', 1, 3],
    ] as const) {
      const out = loadSample(`${name}.phonon`)
      expect(out.warnings).toHaveLength(0)
      const cellText = fs.readFileSync(path.join(SAMPLES, `${name}.cell`), 'utf8')
      const labels = extractKpointLabelsFromCellText(cellText, true)
      const ph = phononDataToMatterviz(out.data.data as any, undefined, labels)
      expect(ph.summary.nAtoms).toBe(ions)
      expect(ph.summary.nBranches).toBe(branches)
      expect(ph.summary.nQpoints).toBeGreaterThan(200)
      expect(ph.summary.hasEigenvectors).toBe(true)
      expect(ph.structure?.sites.length).toBe(ions)
      expect(ph.bandStructure?.branches.length).toBeGreaterThan(0)
      if (name === 'MgO') {
        expect(ph.summary.hasIr).toBe(true)
        expect(ph.spectrum?.modes.length).toBe(6)
      }
    }
  })

  it('adapts test.phonon + test.phonon_dos dispersion & DOS', () => {
    const phOut = loadSample('test.phonon')
    const dosOut = loadSample('test.phonon_dos')
    const ph = phononDataToMatterviz(phOut.data.data as any, dosOut.data.data as any)
    expect(ph.bandStructure).not.toBeNull()
    expect(ph.dos).not.toBeNull()
  })

  it('extracts k-point labels from the raw .cell text', () => {
    const text = (name: string) => fs.readFileSync(path.join(SAMPLES, name), 'utf8')
    const feo = extractKpointLabelsFromCellText(text('FeO.cell'))
    expect(feo.map((l) => l.label)).toEqual(['F', 'GAMMA', 'Z', 'L', 'GAMMA'])
    expect(feo[0].coord).toEqual([0.5, 0.5, 0])
    const si = extractKpointLabelsFromCellText(text('Si2.cell'))
    expect(si.map((l) => l.label)).toEqual(['W', 'L', 'GAMMA', 'X', 'W', 'K'])
    expect(si[5].coord).toEqual([0.375, 0.375, 0.75])
    expect(extractKpointLabelsFromCellText(text('Si2.cell'), true)).toEqual([])
  })

  it('handles comment styles, breaks, lists and the phonon block in .cell labels', () => {
    const cell = [
      '%block BS_KPOINT_PATH',
      '! a pure comment',
      '0.0 0.0 0.0 !G',
      '0.5 0.0 0.0 #X',
      'BREAK',
      '0.5 0.5 0.0 ;  M extra words',
      '0.1 0.2 0.3',
      '0.0 0.5 0.0 Y',
      '%endblock BS_KPOINT_PATH',
      '%block phonon_kpoint_list',
      '0.0 0.0 0.0 1.0 ! gamma',
      '0.25 0.0 0.0 0.5',
      '%endblock phonon_kpoint_list',
    ].join('\n')
    expect(extractKpointLabelsFromCellText(cell)).toEqual([
      { label: 'GAMMA', coord: [0, 0, 0] },
      { label: 'X', coord: [0.5, 0, 0] },
      { label: 'M', coord: [0.5, 0.5, 0] },
      { label: 'Y', coord: [0, 0.5, 0] },
    ])
    expect(extractKpointLabelsFromCellText(cell, true)).toEqual([{ label: 'GAMMA', coord: [0, 0, 0] }])
  })

  it('names Si2 and FeO band path points and branches from the .cell labels', () => {
    const text = (name: string) => fs.readFileSync(path.join(SAMPLES, name), 'utf8')
    const si = bandsDataToMatterviz(
      loadSample('Si2.bands').data.data as any,
      extractKpointLabelsFromCellText(text('Si2.cell')),
    )
    expect(si.bandStructure.branches.map((b) => b.name)).toEqual(['W-L', 'L-GAMMA', 'GAMMA-X', 'X-W', 'W-K'])
    // CASTEP writes the k-points rank by rank; the adapter restores path order
    expect(si.bandStructure.qpoints[0].label).toBe('W')
    expect(si.bandStructure.qpoints.at(-1)?.label).toBe('K')
    expect(si.bandStructure.distance.every((d, i, all) => i === 0 || d >= all[i - 1])).toBe(true)
    expect(Object.keys(si.bandStructure.labels_dict).sort()).toEqual(['GAMMA', 'K', 'L', 'W', 'X'])

    const feo = bandsDataToMatterviz(
      loadSample('FeO.bands').data.data as any,
      extractKpointLabelsFromCellText(text('FeO.cell')),
    )
    expect(feo.bandStructure.branches.map((b) => b.name)).toEqual(['F-GAMMA', 'GAMMA-Z', 'Z-L', 'L-GAMMA'])
  })

  it('builds fat-band projections for FeO (O = species 1, Fe = species 2)', () => {
    const bands = loadSample('FeO.bands').data.data as any
    const pdos = loadSample('FeO.pdos_bin')
    expect(pdos.warnings).toHaveLength(0)
    const pd = pdos.data.data as any
    expect(pd.weights).toBeInstanceOf(Float64Array)
    const structure = cellDataToStructure(loadSample('FeO.cell').data.data as any)
    const proj = buildPdosProjections(bands, pd, structure)
    const ids = proj.options.map((o) => o.id)
    expect(ids).toEqual(expect.arrayContaining(['O', 'Fe', 'O s', 'O p', 'Fe s', 'Fe p', 'Fe d']))
    expect(ids).not.toContain('O d')
    expect(proj.options.find((o) => o.id === 'Fe d')).toMatchObject({ species: 'Fe', orbital: 'd' })
    const firstOfSpecies = (sp: number) => pd.species.indexOf(sp)
    expect(pd.am_channel[firstOfSpecies(1)]).toBe(0)

    const adapted = bandsDataToMatterviz(bands)
    const nk = adapted.summary.nKpoints
    const feD = proj.getWidths('Fe d')
    expect(feD.length).toBe(pd.max_eigenvalues)
    expect(feD[0].length).toBe(nk)
    const fermi = adapted.fermiLevel as number
    const up = adapted.bandStructure.bands
    let nearFermi = 0
    let nearCount = 0
    let farO = 0
    for (let b = 0; b < up.length; b++) {
      for (let k = 0; k < nk; k++) {
        if (Math.abs(up[b][k] - fermi) < 1) {
          nearFermi += feD[b][k]
          nearCount++
        }
      }
    }
    expect(nearCount).toBeGreaterThan(0)
    expect(nearFermi / nearCount).toBeGreaterThan(0.5)
    const oTotal = proj.getWidths('O')
    farO = oTotal.flat().reduce((m, x) => Math.max(m, x), 0)
    expect(farO).toBeGreaterThan(0)
    expect(farO).toBeLessThanOrEqual(1.0001)
    expect(proj.getWidths('Fe d', 1)[0].length).toBe(nk)
  })

  it('falls back to generic species names without a structure', () => {
    const bands = loadSample('FeO.bands').data.data as any
    const pd = loadSample('FeO.pdos_bin').data.data as any
    const proj = buildPdosProjections(bands, pd, null)
    expect(proj.options.map((o) => o.id)).toContain('Species 2 d')
  })

  it('builds Si2 fat-band projections with Si s and Si p', () => {
    const bands = loadSample('Si2.bands').data.data as any
    const pd = loadSample('Si2.pdos_bin').data.data as any
    const structure = cellDataToStructure(loadSample('Si2.cell').data.data as any)
    const proj = buildPdosProjections(bands, pd, structure)
    expect(proj.options.map((o) => o.id)).toEqual(['Si', 'Si s', 'Si p'])
    const nk = bandsDataToMatterviz(bands).summary.nKpoints
    const s = proj.getWidths('Si s')
    const p = proj.getWidths('Si p')
    const tot = proj.getWidths('Si')
    expect(s[0].length).toBe(nk)
    // lowest valence band at Γ is s-like; total is s + p
    expect(s[0].every((x, k) => Math.abs(x + p[0][k] - tot[0][k]) < 1e-9)).toBe(true)
    const gamma = bandsDataToMatterviz(bands).bandStructure.qpoints.findIndex((q) => q.label === 'GAMMA')
    expect(gamma).toBeGreaterThan(0)
    expect(s[0][gamma]).toBeGreaterThan(0.9)
    expect(p[0][gamma]).toBeLessThan(0.05)
    expect(p[3][gamma]).toBeGreaterThan(0.9)
  })

  const integral = (dos: { energies: number[] }, y: number[]) => {
    const dE = dos.energies[1] - dos.energies[0]
    return y.reduce((a, b) => a + b, 0) * dE
  }

  it('computes Si2 electronic DOS and PDOS on a shared grid', () => {
    const bands = loadSample('Si2.bands').data.data as any
    const pd = loadSample('Si2.pdos_bin').data.data as any
    const structure = cellDataToStructure(loadSample('Si2.cell').data.data as any)
    const dos = computeElectronicDos(bands, pd, structure)
    expect(dos.total.energies).toHaveLength(500)
    expect(dos.total.densities).toHaveLength(500)
    expect(dos.total.spin_polarized).toBe(false)
    expect(dos.total.energy_unit).toBe('eV')
    const nBands = bandsDataToMatterviz(bands).summary.nBands
    // 2 electrons per band, k-weights normalised to 1
    expect(integral(dos.total, dos.total.densities)).toBeCloseTo(2 * nBands, 6)
    expect(dos.bySpecies['Si']).toBeDefined()
    expect(dos.projected['Si:s']).toBeDefined()
    expect(dos.projected['Si:p']).toBeDefined()
    expect(dos.projected['Si:s'].energies).toBe(dos.total.energies)
    const sum = integral(dos.total, dos.projected['Si:s'].densities) + integral(dos.total, dos.projected['Si:p'].densities)
    expect(sum).toBeCloseTo(integral(dos.bySpecies['Si'], dos.bySpecies['Si'].densities), 6)
  })

  it('computes spin-polarised FeO electronic DOS and PDOS', () => {
    const bands = loadSample('FeO.bands').data.data as any
    const pd = loadSample('FeO.pdos_bin').data.data as any
    const structure = cellDataToStructure(loadSample('FeO.cell').data.data as any)
    const dos = computeElectronicDos(bands, pd, structure)
    expect(dos.total.spin_polarized).toBe(true)
    expect(dos.total.densities.some((d) => d > 0)).toBe(true)
    expect(dos.total.spin_down_densities?.some((d) => d > 0)).toBe(true)
    expect(dos.bySpecies['Fe']).toBeDefined()
    expect(dos.bySpecies['O']).toBeDefined()
    expect(dos.projected['Fe:d'].spin_down_densities?.some((d) => d > 0)).toBe(true)
  })
})
