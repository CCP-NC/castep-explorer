<script lang="ts">
  import { Bands, BandsAndDos, Dos } from 'matterviz/spectral';
  import type { BaseBandStructure, DosData } from 'matterviz/spectral';
  import type { BandsData, PdosBinDataJs } from 'castep-outputs-wasm';
  import {
    bandsDataToMatterviz,
    buildPdosProjections,
    cellLabelsFromFiles,
    computeElectronicDos,
    projectionDosKey,
  } from '../adapters/bands';
  import type { PdosProjections } from '../adapters/bands';
  import type { SeedGroup } from '../types';
  import { structureFromGroup } from './StructureView.svelte';

  let { group }: { group: SeedGroup } = $props();

  const pdosEntries = $derived(
    group.files.filter((f) => f.format === 'pdos_bin' && f.status === 'ready' && f.parsed),
  );
  const crystal = $derived(structureFromGroup(group)?.crystal ?? null);

  const adapted = $derived.by(() => {
    const entries = group.files.filter((f) => f.format === 'bands' && f.status === 'ready' && f.parsed);
    if (!entries.length) return null;
    try {
      const cellLabels = cellLabelsFromFiles(group.files);
      const all = entries.map((e) => ({
        filename: e.filename,
        data: e.parsed as BandsData,
        adapted: bandsDataToMatterviz(e.parsed as BandsData, cellLabels),
      }));
      // A k-path file drives Bands; only a true k-mesh file drives DOS (never fabricate DOS from a 1D path).
      const path = all.find((x) => !x.adapted.isMesh) ?? null;
      const mesh = all.find((x) => x.adapted.isMesh) ?? null;
      return { ok: true as const, path, mesh };
    } catch (err) {
      return { ok: false as const, error: err instanceof Error ? err.message : String(err) };
    }
  });

  const primary = $derived(adapted?.ok ? (adapted.path ?? adapted.mesh) : null);

  const pathPdosEntry = $derived.by(() => {
    if (!adapted?.ok || !adapted.path || !pdosEntries.length) return null;
    const nk = adapted.path.adapted.summary.nKpoints;
    return (
      pdosEntries.find((f) => (f.parsed as PdosBinDataJs).num_kpoints === nk) ??
      pdosEntries.find((f) => !/[-_]dos\.pdos_bin$/i.test(f.filename)) ??
      null
    );
  });

  const meshPdosEntry = $derived.by(() => {
    if (!adapted?.ok || !adapted.mesh || !pdosEntries.length) return null;
    const nk = adapted.mesh.adapted.summary.nKpoints;
    return pdosEntries.find((f) => (f.parsed as PdosBinDataJs).num_kpoints === nk) ?? null;
  });

  const projections = $derived.by((): PdosProjections | null => {
    if (!adapted?.ok || !adapted.path || !pathPdosEntry) return null;
    try {
      return buildPdosProjections(adapted.path.data, pathPdosEntry.parsed as PdosBinDataJs, crystal);
    } catch {
      return null;
    }
  });

  const dosResult = $derived.by(() => {
    if (!adapted?.ok || !adapted.mesh) return null;
    try {
      const pdos = meshPdosEntry ? (meshPdosEntry.parsed as PdosBinDataJs) : null;
      return computeElectronicDos(adapted.mesh.data, pdos, crystal);
    } catch {
      return null;
    }
  });

  let selected = $state<string[]>([]);
  let ribbonScale = $state(1);

  const activeIds = $derived(selected.filter((id) => projections?.options.some((o) => o.id === id)));

  const bandStructs = $derived.by((): Record<string, BaseBandStructure> => {
    if (!adapted?.ok || !adapted.path) return {};
    const { bandStructure, bandStructs } = adapted.path.adapted;
    if (!projections || activeIds.length === 0) return bandStructs;
    const down = bandStructure.spin_down_bands;
    const { spin_down_bands: _unused, ...upOnly } = bandStructure;
    const entries: Array<[string, BaseBandStructure]> = [];
    const hasDownPdos = ((pathPdosEntry?.parsed as PdosBinDataJs | undefined)?.num_spins ?? 1) > 1;
    for (const id of activeIds) {
      const label = projections.options.find((o) => o.id === id)?.label ?? id;
      if (down && hasDownPdos) {
        entries.push([`${label} (↑)`, { ...upOnly, band_widths: projections.getWidths(id, 0) }]);
        entries.push([`${label} (↓)`, { ...upOnly, bands: down, band_widths: projections.getWidths(id, 1) }]);
      } else {
        entries.push([label, { ...bandStructure, band_widths: projections.getWidths(id, 0) }]);
      }
    }
    return Object.fromEntries(entries);
  });

  const dosRecords = $derived.by((): Record<string, DosData> => {
    if (!dosResult) return {};
    const { total, bySpecies, projected } = dosResult;
    if (activeIds.length === 0) {
      return Object.keys(bySpecies).length ? { Total: total, ...bySpecies } : { Total: total };
    }
    const chosen: Record<string, DosData> = {};
    for (const id of activeIds) {
      const option = projections?.options.find((o) => o.id === id);
      const dos = option && projected[projectionDosKey(option)];
      if (option && dos) chosen[option.label] = dos;
    }
    return { Total: total, ...chosen };
  });

  function toggle(id: string) {
    selected = selected.includes(id) ? selected.filter((x) => x !== id) : [...selected, id];
  }

  const fmtEv = (value: number | null | undefined) => (value == null ? '—' : `${value.toFixed(3)} eV`);

  const gapText = (summary: { isMetal: boolean | null; bandGapEv: number | null }) => {
    if (summary.isMetal) return 'Metal';
    return summary.bandGapEv == null ? 'Unknown' : fmtEv(summary.bandGapEv);
  };
</script>

{#if !adapted}
  <div class="empty">No .bands file in this seed.</div>
{:else if !adapted.ok}
  <div class="banner banner-error">Could not read band structure: {adapted.error}</div>
{:else if primary}
  {@const s = primary.adapted.summary}
  <div class="stats">
    <div class="stat">
      <div class="stat-label">Fermi energy</div>
      <div class="stat-value">{fmtEv(s.fermiEnergyEv)}</div>
    </div>
    <div class="stat">
      <div class="stat-label">Band gap</div>
      <div class="stat-value">
        {gapText(s)}
        {#if s.bandGap}<span class="badge badge-accent">{s.bandGap.isDirect ? 'direct' : 'indirect'}</span>{/if}
      </div>
    </div>
    <div class="stat">
      <div class="stat-label">Spin</div>
      <div class="stat-value">{s.spinPolarized ? 'polarised' : 'unpolarised'}</div>
    </div>
    <div class="stat">
      <div class="stat-label">k-points</div>
      <div class="stat-value">
        {s.nKpoints}
        {#if adapted.path && adapted.mesh}
          <span class="muted small">({adapted.mesh.adapted.summary.nKpoints} DOS)</span>
        {/if}
      </div>
    </div>
    <div class="stat">
      <div class="stat-label">Bands</div>
      <div class="stat-value">{s.nBands}</div>
    </div>
  </div>

  {#if adapted.path && pathPdosEntry && projections && projections.options.length > 0}
    <div class="projection-bar">
      <span class="projection-title">Orbital Projection (Fatbands)</span>
      <div class="chips" role="group" aria-label="Orbital projections">
        <button class="chip" class:active={activeIds.length === 0} onclick={() => (selected = [])}>None</button>
        {#each projections.options as option (option.id)}
          <button
            class="chip"
            class:active={activeIds.includes(option.id)}
            class:sub={option.orbital !== undefined}
            aria-pressed={activeIds.includes(option.id)}
            onclick={() => toggle(option.id)}
          >{option.label}</button>
        {/each}
      </div>
      {#if activeIds.length > 0}
        <button class="btn btn-ghost small" onclick={() => (selected = [])}>Clear</button>
        <label class="field">
          <span>Width</span>
          <input type="range" min="0.5" max="2.5" step="0.1" bind:value={ribbonScale} />
          <span class="scale-value">{ribbonScale.toFixed(1)}×</span>
        </label>
      {/if}
    </div>
  {:else if adapted.path && pathPdosEntry && !projections}
    <div class="banner banner-warning">Could not match the .pdos_bin projections to this band structure.</div>
  {/if}

  <div class="viewer bands-viewer">
    {#if adapted.path && dosResult}
      <BandsAndDos
        band_structs={bandStructs}
        doses={dosRecords}
        fermi_level={adapted.path.adapted.fermiLevel}
        shared_y_axis
        sync_y_zoom
        bands_props={{
          show_gap_annotation: true,
          show_controls: true,
          ribbon_config: { opacity: 0.45, max_width: 8, scale: ribbonScale },
        }}
        dos_props={{
          sigma: 0.05,
          show_controls: true,
          spin_mode: s.spinPolarized ? 'mirror' : null,
          y_axis: { label: '' },
        }}
      />
    {:else if adapted.path}
      <Bands
        band_structs={bandStructs}
        fermi_level={adapted.path.adapted.fermiLevel}
        show_gap_annotation
        show_controls
        ribbon_config={{ opacity: 0.45, max_width: 8, scale: ribbonScale }}
      />
    {:else if dosResult}
      <Dos
        doses={dosRecords}
        fermi_level={adapted.mesh?.adapted.fermiLevel}
        sigma={0.05}
        show_controls
        spin_mode={s.spinPolarized ? 'mirror' : null}
      />
    {/if}
  </div>
{/if}

<style>
  .bands-viewer {
    min-height: 540px;
    height: 600px;
    padding: 8px;
  }

  .projection-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px 14px;
    margin-bottom: 10px;
    padding: 8px 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }

  .projection-title {
    font-weight: 600;
    color: var(--text);
  }

  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .chip {
    padding: 2px 10px;
    border-radius: 999px;
    border: 1px solid var(--border);
    background: var(--surface-2);
    color: var(--text-muted);
    font-size: 12px;
    font-family: var(--font-mono);
    cursor: pointer;
    transition: background 0.15s, border-color 0.15s, color 0.15s;
  }

  .chip:hover {
    border-color: var(--accent);
  }

  .chip.sub {
    font-size: 11px;
  }

  .chip.active {
    color: var(--accent);
    background: var(--accent-soft);
    border-color: var(--accent);
  }

  .field {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
  }

  .scale-value {
    min-width: 3ch;
    font-family: var(--font-mono);
  }

  .small {
    padding: 2px 10px;
    font-size: 12px;
  }
</style>
