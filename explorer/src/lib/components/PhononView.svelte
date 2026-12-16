<script lang="ts">
  import type { PhononData, PhononDosData } from 'castep-outputs-wasm'
  import {
    Bands,
    BandsAndDos,
    Dos,
    FREQUENCY_UNITS,
    IrRamanSpectrum,
    PhononModeExplorer,
    PhononThermalPlot,
  } from 'matterviz/spectral'
  import type {
    FrequencyUnit,
    PhononDos,
    PhononModeData,
    PhononModeSelection,
    SpectrumKind,
  } from 'matterviz/spectral'
  import { cellLabelsFromFiles } from '../adapters/bands'
  import { phononDataToMatterviz, suggestCommensurateSupercell } from '../adapters/phonon'
  import type { PhononForMatterviz } from '../adapters/phonon'
  import { CM1_TO_THZ } from '../adapters/units'
  import type { ParsedFileEntry, SeedGroup } from '../types'

  let { group }: { group: SeedGroup } = $props()

  type TabKey = 'dispersion' | 'modes' | 'ir_raman' | 'thermal'

  const IMAGINARY_THZ = -0.1
  const UNIT_LABELS: Record<string, string> = { THz: 'THz', 'cm^-1': 'cm⁻¹', eV: 'eV', meV: 'meV', Ha: 'Ha' }

  /** The adapter needs a `.phonon`; with only a `.phonon_dos` (cm⁻¹ → THz, per cm⁻¹ → per THz) build the DOS inputs here. */
  function dosOnlyToMatterviz(file: PhononDosData): PhononForMatterviz | null {
    const block = file.dos?.[0]
    if (!block?.freq?.length) return null
    const frequencies = block.freq.map((f) => f * CM1_TO_THZ)
    const dos: PhononDos = { type: 'phonon', frequencies, densities: block.g.map((g) => g / CM1_TO_THZ) }
    const modeData: PhononModeData = { n_atoms: 0, atoms: [], lattice: null, qpoints: [], path_segments: [] }
    return {
      bandStructure: null,
      bandStructs: {},
      dos,
      doses: { 'CASTEP DOS': dos },
      pdos: {},
      modeData,
      dataset: { modes: modeData },
      spectrum: null,
      structure: null,
      summary: {
        nAtoms: 0,
        nBranches: 0,
        nQpoints: 0,
        isPath: false,
        hasEigenvectors: false,
        hasIr: false,
        hasRaman: false,
        hasImaginaryModes: false,
        gammaQpointIdx: null,
      },
    }
  }

  /** `entry.parsed` is the bare payload; tolerate a `{ format, data }` envelope too. */
  function payload<T>(entry: ParsedFileEntry | undefined): T | undefined {
    const parsed = entry?.parsed
    if (parsed && typeof parsed === 'object' && !Array.isArray(parsed) && 'format' in parsed && 'data' in parsed) {
      return parsed.data as T
    }
    return parsed as T | undefined
  }

  const phononEntry = $derived(group.files.find((f) => f.format === 'phonon' && f.status === 'ready' && f.parsed))
  const dosEntry = $derived(group.files.find((f) => f.format === 'phonon_dos' && f.status === 'ready' && f.parsed))
  const pending = $derived(group.files.some((f) => (f.format === 'phonon' || f.format === 'phonon_dos') && f.status === 'parsing'))
  const failed = $derived(
    group.files.filter((f) => (f.format === 'phonon' || f.format === 'phonon_dos') && f.status === 'error'),
  )

  const converted = $derived.by((): { data: PhononForMatterviz | null; error?: string } => {
    const phonon = payload<PhononData>(phononEntry)
    const dos = payload<PhononDosData>(dosEntry)
    if (!phonon && !dos) return { data: null }
    try {
      if (phonon) return { data: phononDataToMatterviz(phonon, dos, cellLabelsFromFiles(group.files, true)) }
      return { data: dosOnlyToMatterviz(dos as PhononDosData) }
    } catch (e) {
      return { data: null, error: e instanceof Error ? e.message : String(e) }
    }
  })
  const data = $derived(converted.data)
  const summary = $derived(data?.summary)

  const hasBands = $derived(!!data?.bandStructure)
  const hasDos = $derived(!!data?.dos)
  const hasModes = $derived(
    !!phononEntry &&
      !!data?.structure &&
      !!summary?.hasEigenvectors &&
      (data?.modeData.qpoints.length ?? 0) > 0,
  )
  const hasSpectrum = $derived(!!data?.spectrum && !!summary && (summary.hasIr || summary.hasRaman))

  const tabs = $derived.by(() => {
    const out: Array<{ key: TabKey; label: string }> = []
    if (hasBands || hasDos) out.push({ key: 'dispersion', label: 'Dispersion & DOS' })
    if (hasModes) out.push({ key: 'modes', label: '3D Mode Explorer' })
    if (hasSpectrum) out.push({ key: 'ir_raman', label: 'IR / Raman' })
    if (hasDos) out.push({ key: 'thermal', label: 'Thermal Properties' })
    return out
  })

  let requestedTab = $state<TabKey | null>(null)
  const activeTab = $derived(tabs.find((t) => t.key === requestedTab)?.key ?? tabs[0]?.key ?? null)

  let units = $state<FrequencyUnit>('cm^-1')
  let thermalEnergyUnit = $state<'eV' | 'kJ/mol'>('kJ/mol')
  let selection = $state<PhononModeSelection | undefined>(undefined)
  let supercell = $state<[number, number, number]>([2, 2, 2])
  let autoFitSupercell = $state(true)
  let irKind = $state<SpectrumKind>('ir')
  $effect(() => {
    if (summary && !summary.hasIr && summary.hasRaman) irKind = 'raman'
  })

  const activeQpoint = $derived.by(() => {
    if (!data?.modeData.qpoints.length) return null
    const idx = selection?.qpoint_idx ?? summary?.gammaQpointIdx ?? 0
    return data.modeData.qpoints[idx] ?? data.modeData.qpoints[0] ?? null
  })

  const supercellSuggestion = $derived.by(() => {
    if (!activeQpoint || !summary) return null
    return suggestCommensurateSupercell(activeQpoint.q_position, summary.nAtoms)
  })

  $effect(() => {
    if (!autoFitSupercell || supercellSuggestion?.kind !== 'ok') return
    const [a, b, c] = supercellSuggestion.supercell
    if (supercell[0] !== a || supercell[1] !== b || supercell[2] !== c) {
      supercell = [a, b, c]
    }
  })

  const minThz = $derived(summary?.minFrequencyCm1 !== undefined ? summary.minFrequencyCm1 * CM1_TO_THZ : undefined)
  const imaginary = $derived(minThz !== undefined && minThz < IMAGINARY_THZ)
  const minorNegative = $derived(!imaginary && !!summary?.hasImaginaryModes)

  function cm1(x: number | undefined): string {
    return x === undefined ? 'n/a' : `${x.toFixed(1)} cm⁻¹`
  }

  const irQpointIdx = $derived.by(() => {
    const q = data?.spectrum?.q_position
    if (!q || !data) return summary?.gammaQpointIdx ?? 0
    const idx = data.modeData.qpoints.findIndex((p) => p.q_position.every((x, i) => Math.abs(x - q[i]) < 1e-6))
    return idx >= 0 ? idx : (summary?.gammaQpointIdx ?? 0)
  })

  function onIrModeSelect(modeIdx: number) {
    selection = { qpoint_idx: irQpointIdx, mode_idx: modeIdx }
  }
</script>

<div class="phonon-view">
  {#if !data}
    <div class="card empty">
      {#if pending}
        Parsing phonon data…
      {:else if converted.error}
        <div>
          <p class="error-text">Could not interpret the phonon data.</p>
          <p class="muted small">{converted.error}</p>
        </div>
      {:else if failed.length}
        <div>
          <p class="error-text">Failed to parse {failed.map((f) => f.filename).join(', ')}.</p>
          <p class="muted small">{failed[0].error ?? ''}</p>
        </div>
      {:else}
        No .phonon or .phonon_dos file in this seed group.
      {/if}
    </div>
  {:else if summary}
    <!-- Summary bar -->
    <div class="card summary">
      <div class="stats">
        {#if phononEntry}
          <div class="stat"><span class="label">Ions</span><span class="value">{summary.nAtoms}</span></div>
          <div class="stat"><span class="label">Branches</span><span class="value">{summary.nBranches}</span></div>
          <div class="stat">
            <span class="label">q-points</span>
            <span class="value">{summary.nQpoints}{#if summary.nQpoints}<span class="tag">{summary.isPath ? 'path' : 'grid'}</span>{/if}</span>
          </div>
          <div class="stat">
            <span class="label">Frequency range</span>
            <span class="value">{cm1(summary.minFrequencyCm1)} → {cm1(summary.maxFrequencyCm1)}</span>
          </div>
        {/if}
        <div class="stat">
          <span class="label">Files</span>
          <span class="value files">
            {#if phononEntry}<span class="chip">.phonon</span>{/if}
            {#if dosEntry}<span class="chip">.phonon_dos</span>{/if}
          </span>
        </div>
        <label class="unit-select">
          <span class="label">Frequency unit</span>
          <select bind:value={units}>
            {#each FREQUENCY_UNITS as unit}
              <option value={unit}>{UNIT_LABELS[unit] ?? unit}</option>
            {/each}
          </select>
        </label>
      </div>
      {#if imaginary}
        <div class="alert error" role="alert">
          <strong>Imaginary modes detected.</strong>
          Lowest frequency is {cm1(summary.minFrequencyCm1)} ({minThz?.toFixed(2)} THz), which signals a dynamical
          instability: the structure is not at a minimum of the energy surface, or the cell, cutoff, k-points or
          q-point sampling are not converged.
        </div>
      {:else if minorNegative}
        <div class="alert info">
          Slightly negative frequency ({cm1(summary.minFrequencyCm1)}). Small values at Γ are usually numerical noise
          in the acoustic sum rule.
        </div>
      {/if}
      {#if hasBands && !summary.isPath && phononEntry}
        <div class="alert info">
          The q-points form a grid rather than a high-symmetry path, so the dispersion plot is only indicative.
        </div>
      {/if}
    </div>

    {#if tabs.length}
      <div class="tabs" role="tablist" aria-label="Phonon views">
        {#each tabs as tab (tab.key)}
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === tab.key}
            class:active={activeTab === tab.key}
            onclick={() => (requestedTab = tab.key)}
          >
            {tab.label}
          </button>
        {/each}
      </div>

      <div class="card panel">
        {#if activeTab === 'dispersion'}
          <div class="viz tall">
            {#if hasBands && hasDos}
              <BandsAndDos
                band_structs={data.bandStructs}
                doses={data.doses}
                structure={data.structure ?? undefined}
                bind:units
                bands_props={{ shade_imaginary_modes: true }}
                style="height: 100%"
              />
            {:else if hasBands}
              <Bands
                band_structs={data.bandStructs}
                structure={data.structure ?? undefined}
                bind:units
                shade_imaginary_modes={true}
                style="height: 100%"
              />
            {:else}
              <Dos doses={data.doses} bind:units style="height: 100%" />
            {/if}
          </div>
        {:else if activeTab === 'modes'}
          <div class="mode-bar">
            <label class="auto-fit">
              <input type="checkbox" bind:checked={autoFitSupercell} />
              <span>Auto-fit periodic supercell</span>
            </label>
            {#if supercellSuggestion?.kind === 'ok'}
              {@const s = supercellSuggestion.supercell}
              {@const matches = supercell[0] === s[0] && supercell[1] === s[1] && supercell[2] === s[2]}
              <button
                type="button"
                class="fit-btn"
                disabled={matches}
                onclick={() => (supercell = [...s] as [number, number, number])}
              >
                Fit {s.join('×')} ({supercellSuggestion.atoms} atoms)
              </button>
            {:else if supercellSuggestion?.kind === 'too_large'}
              <span class="muted small">
                Periodic supercell {supercellSuggestion.supercell.join('×')} ({supercellSuggestion.atoms} atoms) is too large; keeping {supercell.join('×')}.
              </span>
            {:else if supercellSuggestion?.kind === 'incommensurate'}
              <span class="muted small">
                q = ({activeQpoint?.q_position.map((x) => x.toFixed(3)).join(', ')}) is not periodic in a small supercell; keeping {supercell.join('×')}.
              </span>
            {/if}
          </div>
          <div class="viz tall">
            <PhononModeExplorer phonons={data.dataset} bind:selection bind:supercell style="height: 100%" />
          </div>
        {:else if activeTab === 'ir_raman' && data.spectrum}
          <p class="hint muted small">
            Intensities at q = ({data.spectrum.q_position.map((x) => x.toFixed(3)).join(', ')}).
            {#if selection && hasModes}
              Mode {selection.mode_idx + 1} selected.
              <button type="button" class="link" onclick={() => (requestedTab = 'modes')}>View in 3D Mode Explorer →</button>
            {:else if hasModes}
              Click a peak to select a mode, then open it in the 3D Mode Explorer.
            {/if}
          </p>
          <div class="viz medium">
            <IrRamanSpectrum
              spectrum={data.spectrum}
              kind={irKind}
              bind:units
              selected_mode_idx={selection?.mode_idx ?? null}
              on_mode_select={onIrModeSelect}
              style="height: 100%"
            />
          </div>
        {:else if activeTab === 'thermal' && data.dos}
          <div class="thermal-controls">
            <label class="unit-select inline">
              <span class="label">Energy unit</span>
              <select bind:value={thermalEnergyUnit}>
                <option value="kJ/mol">kJ/mol</option>
                <option value="eV">eV</option>
              </select>
            </label>
            <span class="muted small">Harmonic free energy, entropy and heat capacity from the phonon DOS.</span>
          </div>
          <div class="viz medium">
            <PhononThermalPlot dos={data.dos} energy_unit={thermalEnergyUnit} style="height: 100%" />
          </div>
        {/if}
      </div>
    {:else}
      <div class="card empty">
        The phonon files were parsed but contain no q-points or DOS data to plot.
      </div>
    {/if}
  {/if}
</div>

<style>
  .phonon-view {
    display: flex;
    flex-direction: column;
    gap: 12px;
    color: var(--text, #e6e8ec);
    font-size: 0.9rem;
    min-width: 0;
  }
  .card {
    background: var(--surface, #181b22);
    border: 1px solid var(--border, #2a2f3a);
    border-radius: 10px;
    padding: 12px 14px;
    min-width: 0;
  }
  .muted {
    color: var(--text-muted, #8b93a3);
  }
  .small {
    font-size: 0.8rem;
  }
  .error-text {
    color: var(--danger, #e5534b);
    margin: 0 0 4px;
  }
  .empty {
    display: grid;
    place-items: center;
    padding: 32px 16px;
    text-align: center;
    color: var(--text-muted, #8b93a3);
  }

  /* Summary */
  .stats {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    gap: 8px 28px;
  }
  .stat,
  .unit-select {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .label {
    font-size: 0.7rem;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-muted, #8b93a3);
  }
  .value {
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .value.files {
    display: flex;
    gap: 4px;
  }
  .tag {
    margin-left: 6px;
    padding: 0 6px;
    font-size: 0.7rem;
    font-weight: 500;
    border-radius: 999px;
    border: 1px solid var(--border, #2a2f3a);
    color: var(--text-muted, #8b93a3);
  }
  .chip {
    padding: 1px 8px;
    font-size: 0.75rem;
    font-weight: 500;
    border-radius: 999px;
    border: 1px solid var(--border, #2a2f3a);
    background: var(--bg, #0f1115);
  }
  .unit-select {
    margin-left: auto;
  }
  .unit-select.inline {
    margin-left: 0;
    flex-direction: row;
    align-items: center;
    gap: 8px;
  }
  select {
    font: inherit;
    padding: 3px 8px;
    border-radius: 6px;
    border: 1px solid var(--border, #2a2f3a);
    background: var(--bg, #0f1115);
    color: var(--text, #e6e8ec);
  }
  .alert {
    margin-top: 10px;
    padding: 8px 12px;
    border-radius: 8px;
    border: 1px solid;
    line-height: 1.45;
  }
  .alert.error {
    color: var(--danger, #e5534b);
    background: color-mix(in srgb, var(--danger, #e5534b) 12%, transparent);
  }
  .alert.error strong {
    color: inherit;
  }
  .alert.info {
    color: var(--text-muted, #8b93a3);
    border-color: var(--border, #2a2f3a);
    background: var(--bg, #0f1115);
  }

  /* Tabs */
  .tabs {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    border-bottom: 1px solid var(--border, #2a2f3a);
  }
  .tabs button {
    font: inherit;
    padding: 7px 14px;
    border: 1px solid transparent;
    border-bottom: none;
    border-radius: 8px 8px 0 0;
    background: transparent;
    color: var(--text-muted, #8b93a3);
    cursor: pointer;
    margin-bottom: -1px;
  }
  .tabs button:hover {
    color: var(--text, #e6e8ec);
  }
  .tabs button.active {
    color: var(--text, #e6e8ec);
    background: var(--surface, #181b22);
    border-color: var(--border, #2a2f3a);
    box-shadow: inset 0 2px 0 var(--accent, #4c8bf5);
  }

  /* Panels */
  .panel {
    padding: 10px;
  }
  .viz {
    min-width: 0;
    border-radius: 8px;
    overflow: hidden;
  }
  .viz.tall {
    height: 580px;
  }
  .viz.medium {
    height: 440px;
  }
  .hint {
    margin: 0 0 8px;
    line-height: 1.4;
  }
  .mode-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px 14px;
    margin-bottom: 8px;
    font-size: 12px;
  }
  .auto-fit {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
    user-select: none;
  }
  .fit-btn {
    padding: 3px 10px;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: var(--surface-2);
    color: var(--text);
    font-size: 12px;
    font-family: var(--font-mono);
    cursor: pointer;
  }
  .fit-btn:hover:not(:disabled) {
    border-color: var(--accent);
    color: var(--accent);
  }
  .fit-btn:disabled {
    opacity: 0.55;
    cursor: default;
  }
  .thermal-controls {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px;
    margin-bottom: 8px;
  }
  .link {
    font: inherit;
    padding: 0;
    border: none;
    background: none;
    color: var(--accent, #4c8bf5);
    cursor: pointer;
  }
  .link:hover {
    text-decoration: underline;
  }
</style>
