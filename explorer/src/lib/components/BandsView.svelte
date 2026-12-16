<script lang="ts">
  import { Bands } from 'matterviz/spectral';
  import type { BaseBandStructure } from 'matterviz/spectral';
  import type { BandsData, PdosBinDataJs } from 'castep-outputs-wasm';
  import { bandsDataToMatterviz, buildPdosProjections, cellLabelsFromFiles } from '../adapters/bands';
  import type { PdosProjections } from '../adapters/bands';
  import type { SeedGroup } from '../types';
  import { structureFromGroup } from './StructureView.svelte';

  let { group }: { group: SeedGroup } = $props();

  const entry = $derived(group.files.find((f) => f.format === 'bands' && f.status === 'ready'));
  const pdosEntry = $derived(group.files.find((f) => f.format === 'pdos_bin' && f.status === 'ready' && f.parsed));

  const result = $derived.by(() => {
    if (!entry?.parsed) return null;
    try {
      const cellLabels = cellLabelsFromFiles(group.files);
      return { ok: true as const, data: bandsDataToMatterviz(entry.parsed as BandsData, cellLabels) };
    } catch (err) {
      return { ok: false as const, error: err instanceof Error ? err.message : String(err) };
    }
  });

  const projections = $derived.by((): PdosProjections | null => {
    if (!entry?.parsed || !pdosEntry) return null;
    try {
      const crystal = structureFromGroup(group)?.crystal ?? null;
      return buildPdosProjections(entry.parsed as BandsData, pdosEntry.parsed as PdosBinDataJs, crystal);
    } catch {
      return null;
    }
  });

  let selected = $state<string[]>([]);
  let ribbonScale = $state(1);
  let spinIdx = $state(0);

  const activeIds = $derived(selected.filter((id) => projections?.options.some((o) => o.id === id)));
  const hasSpinChoice = $derived(
    !!result?.ok && result.data.summary.spinPolarized && ((pdosEntry?.parsed as PdosBinDataJs | undefined)?.num_spins ?? 1) > 1,
  );
  const spin = $derived(hasSpinChoice ? spinIdx : 0);

  const bandStructs = $derived.by((): Record<string, BaseBandStructure> => {
    if (!result?.ok) return {};
    const { bandStructure, bandStructs } = result.data;
    if (!projections || activeIds.length === 0) return bandStructs;
    const down = bandStructure.spin_down_bands;
    const { spin_down_bands: _unused, ...rest } = bandStructure;
    const base = spin === 1 && down ? { ...rest, bands: down } : bandStructure;
    return Object.fromEntries(
      activeIds.map((id) => [
        projections.options.find((o) => o.id === id)?.label ?? id,
        { ...base, band_widths: projections.getWidths(id, spin) },
      ]),
    );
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

{#if !entry}
  <div class="empty">No .bands file in this seed.</div>
{:else if result && !result.ok}
  <div class="banner banner-error">Could not read band structure: {result.error}</div>
{:else if result?.ok}
  {@const s = result.data.summary}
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
      <div class="stat-value">{s.nKpoints}</div>
    </div>
    <div class="stat">
      <div class="stat-label">Bands</div>
      <div class="stat-value">{s.nBands}</div>
    </div>
  </div>

  {#if pdosEntry && projections && projections.options.length > 0}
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
      {#if hasSpinChoice}
        <label class="field">
          <span>Spin</span>
          <select bind:value={spinIdx}>
            <option value={0}>↑ up</option>
            <option value={1}>↓ down</option>
          </select>
        </label>
      {/if}
    </div>
  {:else if pdosEntry && !projections}
    <div class="banner banner-warning">Could not match the .pdos_bin projections to this band structure.</div>
  {/if}

  <div class="viewer bands-viewer">
    <Bands
      band_structs={bandStructs}
      fermi_level={result.data.fermiLevel}
      ribbon_config={{ opacity: 0.45, max_width: 8, scale: ribbonScale }}
    />
  </div>
{/if}

<style>
  .bands-viewer {
    height: 520px;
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

  select {
    padding: 2px 6px;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: var(--surface-2);
  }
</style>
