<script lang="ts">
  import { Structure } from 'matterviz/structure';
  import {
    VolumeSliceView,
    VolumeSliceControls,
    IsosurfaceControls,
    DEFAULT_ISOSURFACE_SETTINGS,
    auto_isosurface_settings,
    create_volume_slice_settings,
  } from 'matterviz/isosurface';
  import type { IsosurfaceSettings, VolumetricData, VolumeSliceSettings } from 'matterviz/isosurface';
  import type { GridDataJs } from 'castep-outputs-wasm';
  import { gridDataToScalarGrid, tileVolume } from '../adapters/volumetric';
  import type { ScalarGridResult } from '../adapters/volumetric';
  import { structureFromGroup } from './StructureView.svelte';
  import type { SeedGroup } from '../types';

  let { group }: { group: SeedGroup } = $props();

  const GRID_FORMATS = ['den_fmt', 'pot_fmt', 'elf_fmt', 'chdiff_fmt'];

  const gridFiles = $derived(
    group.files.filter((f) => f.status === 'ready' && GRID_FORMATS.includes(f.format) && f.parsed),
  );

  let selectedFileId = $state<string | null>(null);
  let selectedColumn = $state(0);
  let mode = $state<'isosurface' | 'slice'>('isosurface');

  const activeFile = $derived(gridFiles.find((f) => f.id === selectedFileId) ?? gridFiles[0]);
  const columnCount = $derived((activeFile?.parsed as GridDataJs | undefined)?.columns.length ?? 0);
  const columnIndex = $derived(Math.max(0, Math.min(selectedColumn, columnCount - 1)));
  const fallbackStructure = $derived(structureFromGroup(group)?.crystal ?? null);

  type View =
    | { ok: true; grid: ScalarGridResult; volume: VolumetricData }
    | { ok: false; error: string };

  const view = $derived.by((): View | null => {
    if (!activeFile) return null;
    try {
      const grid = gridDataToScalarGrid(activeFile.parsed as GridDataJs, columnIndex, fallbackStructure);
      const volume: VolumetricData = {
        ...grid.volume,
        id: `vol-${activeFile.id}-${grid.columnIndex}`,
        label: `${activeFile.filename}: ${grid.columnName}`,
      };
      return { ok: true, grid, volume };
    } catch (err) {
      return { ok: false, error: err instanceof Error ? err.message : String(err) };
    }
  });

  let isoSettings = $state<IsosurfaceSettings>({ ...DEFAULT_ISOSURFACE_SETTINGS, layers: [] });
  let sliceSettings = $state<Partial<VolumeSliceSettings>>(create_volume_slice_settings());
  let sliceRepeat = $state<[number, number, number]>([1, 1, 1]);
  let lastVolumeId = '';

  const sliceVolume = $derived(view?.ok ? tileVolume(view.volume, sliceRepeat) : null);

  $effect(() => {
    if (view?.ok && view.volume.id !== lastVolumeId) {
      lastVolumeId = view.volume.id;
      isoSettings = auto_isosurface_settings(view.volume);
    }
  });

  const fmt = (x: number) =>
    Math.abs(x) >= 1e4 || (Math.abs(x) < 1e-3 && x !== 0) ? x.toExponential(3) : x.toFixed(4);
</script>

{#if gridFiles.length === 0}
  <div class="empty">No volumetric grid (.den_fmt, .pot_fmt, .elf_fmt, .chdiff_fmt) in this seed.</div>
{:else}
  <div class="toolbar">
    {#if gridFiles.length > 1}
      <label class="field">
        <span class="muted small">File</span>
        <select bind:value={selectedFileId}>
          {#each gridFiles as file (file.id)}
            <option value={file.id}>{file.filename}</option>
          {/each}
        </select>
      </label>
    {/if}

    {#if view?.ok && columnCount > 1}
      <div class="segmented" role="group" aria-label="Grid column">
        {#each view.grid.columns as name, i (i)}
          <button class:active={i === columnIndex} onclick={() => (selectedColumn = i)}>{name}</button>
        {/each}
      </div>
    {/if}

    <div class="segmented spacer-left" role="group" aria-label="Display mode">
      <button class:active={mode === 'isosurface'} onclick={() => (mode = 'isosurface')}>3D Isosurface</button>
      <button class:active={mode === 'slice'} onclick={() => (mode = 'slice')}>2D Slices</button>
    </div>
  </div>

  {#if view && !view.ok}
    <div class="banner banner-error">Could not read grid: {view.error}</div>
  {:else if view?.ok}
    {@const grid = view.grid}
    {#if grid.truncated}
      <div class="banner banner-warning">
        File ended early: {grid.pointsRead.toLocaleString()} of {grid.grid.dims.reduce((n, d) => n * d, 1).toLocaleString()} points read.
        Missing points are zero.
      </div>
    {/if}

    <div class="stats">
      <div class="stat">
        <div class="stat-label">Grid</div>
        <div class="stat-value">{grid.grid.dims.join(' × ')}</div>
      </div>
      <div class="stat">
        <div class="stat-label">Spins</div>
        <div class="stat-value">{grid.nspins}</div>
      </div>
      <div class="stat">
        <div class="stat-label">Min</div>
        <div class="stat-value">{fmt(view.volume.data_range.min)}</div>
      </div>
      <div class="stat">
        <div class="stat-label">Max</div>
        <div class="stat-value">{fmt(view.volume.data_range.max)}</div>
      </div>
      <div class="stat">
        <div class="stat-label">Mean</div>
        <div class="stat-value">{fmt(view.volume.data_range.mean)}</div>
      </div>
    </div>
    {#if grid.dataDescription}
      <p class="muted small description mono">{grid.dataDescription}</p>
    {/if}

    {#if mode === 'slice' && sliceVolume}
      <div class="vol-layout">
        <div class="viewer vol-canvas">
          <VolumeSliceView volume={sliceVolume} bind:settings={sliceSettings} />
        </div>
        <aside class="card vol-controls">
          <h3 class="controls-title">Slice Supercell</h3>
          <div class="supercell-row">
            <div class="segmented" role="group" aria-label="Supercell presets">
              {#each [1, 2, 3] as n (n)}
                <button
                  class:active={sliceRepeat[0] === n && sliceRepeat[1] === n && sliceRepeat[2] === n}
                  onclick={() => (sliceRepeat = [n, n, n])}
                >
                  {n}×{n}×{n}
                </button>
              {/each}
            </div>
            <div class="supercell-inputs">
              {#each ['a', 'b', 'c'] as axis, idx (axis)}
                <label class="axis-input">
                  <span class="muted small">{axis}</span>
                  <input
                    type="number"
                    min="1"
                    max="4"
                    value={sliceRepeat[idx]}
                    oninput={(e) => {
                      const v = Math.max(1, Math.min(4, Number((e.currentTarget as HTMLInputElement).value) || 1));
                      const next: [number, number, number] = [...sliceRepeat];
                      next[idx] = v;
                      sliceRepeat = next;
                    }}
                  />
                </label>
              {/each}
            </div>
          </div>

          <h3 class="controls-title" style="margin-top: 14px">Slice Controls</h3>
          <VolumeSliceControls
            bind:settings={sliceSettings}
            volumes={[sliceVolume]}
            active_volume_id={sliceVolume.id}
            show_plane_toggle={false}
          />
        </aside>
      </div>
    {:else if grid.structure}
      <div class="vol-layout">
        <div class="viewer vol-canvas">
          <Structure
            structure={grid.structure}
            volumetric_data={[view.volume]}
            active_volume_id={view.volume.id}
            bind:isosurface_settings={isoSettings}
            bind:slice_settings={sliceSettings}
          />
        </div>
        <aside class="card vol-controls">
          <h3 class="controls-title">Isosurface Controls</h3>
          <IsosurfaceControls
            bind:settings={isoSettings}
            volumes={[view.volume]}
            active_volume_id={view.volume.id}
          />
        </aside>
      </div>
    {:else}
      <div class="banner banner-warning">
        The grid header has no lattice and no .cell or .castep structure was found to render it.
      </div>
    {/if}
  {/if}
{/if}

<style>
  .toolbar {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    align-items: center;
    margin-bottom: 12px;
  }

  .spacer-left {
    margin-left: auto;
  }

  .field {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  select {
    padding: 4px 8px;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: var(--surface-2);
  }

  .description {
    margin: -4px 0 10px;
    overflow-wrap: anywhere;
  }

  .vol-layout {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 290px;
    gap: 12px;
    align-items: start;
  }

  .vol-canvas {
    min-height: 560px;
  }

  .vol-controls {
    padding: 12px;
    max-height: 620px;
    overflow-y: auto;
  }

  .controls-title {
    font-size: 13px;
    font-weight: 600;
    margin: 0 0 10px;
    color: var(--text-muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .supercell-row {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .supercell-inputs {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 6px;
  }

  .axis-input {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .axis-input input {
    width: 100%;
    padding: 4px 6px;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: var(--surface-2);
    color: var(--text);
    font-size: 12px;
  }

  @media (max-width: 960px) {
    .vol-layout {
      grid-template-columns: 1fr;
    }
  }
</style>
