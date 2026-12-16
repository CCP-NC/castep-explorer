<script lang="ts">
  import { onDestroy } from 'svelte';
  import { ParseWorkerClient } from './lib/worker/client';
  import {
    SAMPLE_BUNDLES,
    availableTabsForSeed,
    detectFormat,
    extractSeedAndExt,
    groupBySeed,
    sampleUrl,
  } from './lib/seed-grouper';
  import type { ParsedFileEntry, SeedGroup, ViewTab } from './lib/types';
  import DropZone, { filesFromDataTransfer } from './lib/components/DropZone.svelte';
  import Sidebar from './lib/components/Sidebar.svelte';
  import GeomOptView from './lib/components/GeomOptView.svelte';
  import MdView from './lib/components/MdView.svelte';
  import PhononView from './lib/components/PhononView.svelte';
  import BandsView from './lib/components/BandsView.svelte';
  import VolumetricView from './lib/components/VolumetricView.svelte';
  import StructureView from './lib/components/StructureView.svelte';
  import InspectorView from './lib/components/InspectorView.svelte';

  type Theme = 'dark' | 'light';

  const TAB_LABELS: Record<ViewTab, string> = {
    geom_opt: 'Geometry optimisation',
    md: 'Molecular dynamics',
    phonon: 'Phonons',
    bands: 'Bands',
    volumetric: 'Volumetric',
    structure: 'Structure',
    inspector: 'Inspector',
  };

  interface IngestItem {
    filename: string;
    buffer: ArrayBuffer;
    sizeBytes: number;
  }

  const client = new ParseWorkerClient();
  onDestroy(() => client.dispose());

  let nextId = 0;
  let entries = $state.raw<ParsedFileEntry[]>([]);
  let selectedSeed = $state<string | null>(null);
  let activeTab = $state<ViewTab>('geom_opt');
  let loadingSample = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let dragging = $state(false);
  let dragDepth = 0;
  let theme = $state<Theme>(localStorage.getItem('castep-explorer-theme') === 'light' ? 'light' : 'dark');

  const groups = $derived(groupBySeed(entries));
  const activeGroup = $derived<SeedGroup | null>(groups.find((g) => g.seed === selectedSeed) ?? groups[0] ?? null);
  const tabs = $derived<ViewTab[]>(activeGroup ? availableTabsForSeed(activeGroup) : []);
  const tab = $derived<ViewTab | null>(
    tabs.includes(activeTab) ? activeTab : tabs.includes('geom_opt') ? 'geom_opt' : (tabs[0] ?? null),
  );

  $effect(() => {
    document.documentElement.dataset.theme = theme;
    localStorage.setItem('castep-explorer-theme', theme);
  });

  function toggleTheme() {
    theme = theme === 'dark' ? 'light' : 'dark';
  }

  function errorMessage(err: unknown): string {
    return err instanceof Error ? err.message : String(err);
  }

  function report(err: unknown) {
    notice = errorMessage(err);
  }

  function updateEntry(id: string, patch: Partial<ParsedFileEntry>) {
    entries = entries.map((e) => (e.id === id ? { ...e, ...patch } : e));
  }

  async function parseEntry(
    entry: ParsedFileEntry,
    buffer: ArrayBuffer,
    options: { castepFilters?: string; patch?: Partial<ParsedFileEntry> } = {},
  ) {
    try {
      const { data, warnings } = await client.parseFile(entry.filename, buffer, {
        castepFilters: options.castepFilters,
        onProgress: (frames) => updateEntry(entry.id, { progress: { frames } }),
      });
      updateEntry(entry.id, {
        ...options.patch,
        status: 'ready',
        format: data.format ?? entry.format,
        parsed: data.data,
        warnings: warnings.map((w) => ({ line: w.line, message: w.message, severity: w.severity })),
        progress: undefined,
        error: undefined,
      });
    } catch (err) {
      updateEntry(entry.id, { status: 'error', error: errorMessage(err), progress: undefined });
    }
  }

  async function ingest(items: IngestItem[]) {
    const replaced = new Set(items.map((item) => item.filename));
    const created = items.map((item): ParsedFileEntry => {
      const { seed, ext } = extractSeedAndExt(item.filename);
      return {
        id: String(++nextId),
        filename: item.filename,
        seed,
        ext,
        format: detectFormat(item.filename),
        sizeBytes: item.sizeBytes,
        status: 'parsing',
        warnings: [],
        rawBuffer: item.buffer,
      };
    });
    entries = [...entries.filter((e) => !replaced.has(e.filename)), ...created];
    if (created.length > 0) selectedSeed = created[0].seed;
    await Promise.all(created.map((entry, i) => parseEntry(entry, items[i].buffer)));
  }

  async function addFiles(files: File[]) {
    const visible = files.filter((f) => !f.name.startsWith('.'));
    const supported = visible.filter((f) => detectFormat(f.name) !== 'unknown');
    const skipped = visible.length - supported.length;
    notice = skipped > 0 ? `Skipped ${skipped} unsupported ${skipped === 1 ? 'file' : 'files'}.` : null;
    if (supported.length === 0) return;
    const items = await Promise.all(
      supported.map(async (file) => ({ filename: file.name, buffer: await file.arrayBuffer(), sizeBytes: file.size })),
    );
    await ingest(items);
  }

  function queueFiles(files: File[]) {
    addFiles(files).catch(report);
  }

  async function handleLoadSample(bundleId: string) {
    const bundle = SAMPLE_BUNDLES.find((b) => b.id === bundleId);
    if (!bundle || loadingSample) return;
    loadingSample = bundleId;
    notice = null;
    try {
      const items = await Promise.all(
        bundle.files.map(async (filename): Promise<IngestItem> => {
          const res = await fetch(sampleUrl(filename));
          if (!res.ok) throw new Error(`Could not fetch ${filename} (HTTP ${res.status})`);
          const buffer = await res.arrayBuffer();
          return { filename, buffer, sizeBytes: buffer.byteLength };
        }),
      );
      await ingest(items);
    } catch (err) {
      report(err);
    } finally {
      loadingSample = null;
    }
  }

  async function handleLoadFullScf(entry: ParsedFileEntry) {
    if (!entry.rawBuffer) return;
    await parseEntry(entry, entry.rawBuffer, { castepFilters: 'FULL', patch: { fullScfLoaded: true } });
  }

  function removeSeed(seed: string) {
    entries = entries.filter((e) => e.seed !== seed);
    if (selectedSeed === seed) selectedSeed = null;
    if (entries.length === 0) notice = null;
  }

  function hasFiles(event: DragEvent): boolean {
    return event.dataTransfer?.types.includes('Files') ?? false;
  }

  function onDragEnter(event: DragEvent) {
    if (!hasFiles(event)) return;
    dragDepth++;
    dragging = true;
  }

  function onDragOver(event: DragEvent) {
    if (hasFiles(event)) event.preventDefault();
  }

  function onDragLeave(event: DragEvent) {
    if (!hasFiles(event)) return;
    dragDepth = Math.max(0, dragDepth - 1);
    if (dragDepth === 0) dragging = false;
  }

  function onWindowDrop(event: DragEvent) {
    dragDepth = 0;
    dragging = false;
    if (event.defaultPrevented || !event.dataTransfer || !hasFiles(event)) return;
    event.preventDefault();
    filesFromDataTransfer(event.dataTransfer).then(queueFiles).catch(report);
  }
</script>

<svelte:window
  ondragenter={onDragEnter}
  ondragover={onDragOver}
  ondragleave={onDragLeave}
  ondrop={onWindowDrop}
/>

<div class="app">
  <header class="topbar">
    <div class="brand">
      <span class="brand-mark" aria-hidden="true"></span>
      <span class="brand-name">CASTEP Explorer</span>
    </div>
    <div class="spacer"></div>
    <button class="btn btn-ghost" onclick={toggleTheme} aria-label="Switch to {theme === 'dark' ? 'light' : 'dark'} theme">
      {theme === 'dark' ? 'Light theme' : 'Dark theme'}
    </button>
  </header>

  <div class="exp-banner" role="note">
    Experimental CASTEP explorer — not yet fully tested. Use at your own risk.
  </div>

  {#if dragging}
    <div class="drop-overlay" aria-hidden="true">
      <div class="drop-overlay-card">Drop to add files or folders</div>
    </div>
  {/if}

  {#if entries.length === 0}
    <main class="landing">
      <DropZone onFiles={queueFiles} onLoadSample={handleLoadSample} {loadingSample} />
      {#if notice}
        <p class="banner banner-warning notice">{notice}</p>
      {/if}
    </main>
  {:else}
    <div class="workspace">
      <Sidebar
        groups={groups}
        selectedSeed={activeGroup?.seed ?? null}
        onSelectSeed={(seed) => (selectedSeed = seed)}
        onRemoveSeed={removeSeed}
        onAddFiles={queueFiles}
        onLoadSample={handleLoadSample}
      />

      <section class="content">
        {#if activeGroup && tab}
          <div class="tabs" role="tablist" aria-label="Views">
            {#each tabs as t (t)}
              <button
                role="tab"
                class="tab"
                class:active={t === tab}
                aria-selected={t === tab}
                onclick={() => (activeTab = t)}
              >{TAB_LABELS[t]}</button>
            {/each}
          </div>

          {#if notice}
            <p class="banner banner-warning notice">{notice}</p>
          {/if}

          <div class="view" role="tabpanel">
            {#if tab === 'geom_opt'}
              <GeomOptView group={activeGroup} onLoadFullScf={handleLoadFullScf} />
            {:else if tab === 'md'}
              <MdView group={activeGroup} />
            {:else if tab === 'phonon'}
              <PhononView group={activeGroup} />
            {:else if tab === 'bands'}
              <BandsView group={activeGroup} />
            {:else if tab === 'volumetric'}
              <VolumetricView group={activeGroup} />
            {:else if tab === 'structure'}
              <StructureView group={activeGroup} />
            {:else}
              <InspectorView group={activeGroup} />
            {/if}
          </div>
        {/if}
      </section>
    </div>
  {/if}
</div>

<style>
  .app {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }

  .topbar {
    display: flex;
    align-items: center;
    gap: 14px;
    height: 52px;
    padding: 0 18px;
    border-bottom: 1px solid var(--border);
    background: var(--surface);
    flex-shrink: 0;
  }

  .brand {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .brand-mark {
    width: 18px;
    height: 18px;
    border-radius: 5px;
    border: 2px solid var(--accent);
    box-shadow: inset 0 0 0 3px var(--bg), inset 0 0 0 5px var(--accent);
  }

  .brand-name {
    font-weight: 700;
    letter-spacing: -0.01em;
    font-size: 15px;
  }

  .spacer {
    flex: 1;
  }

  .exp-banner {
    padding: 6px 18px;
    font-size: 12px;
    text-align: center;
    color: var(--warning);
    background: color-mix(in srgb, var(--warning) 10%, var(--surface));
    border-bottom: 1px solid color-mix(in srgb, var(--warning) 30%, var(--border));
    flex-shrink: 0;
  }

  .landing {
    flex: 1;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
  }

  .workspace {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: 264px minmax(0, 1fr);
  }

  .content {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    overflow-y: auto;
    padding: 14px 20px 28px;
  }

  .tabs {
    display: flex;
    gap: 2px;
    border-bottom: 1px solid var(--border);
    margin-bottom: 14px;
    overflow-x: auto;
    flex-shrink: 0;
  }

  .tab {
    padding: 8px 12px;
    border: none;
    border-bottom: 2px solid transparent;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
    white-space: nowrap;
    margin-bottom: -1px;
  }

  .tab:hover {
    color: var(--text);
  }

  .tab.active {
    color: var(--accent);
    border-bottom-color: var(--accent);
    font-weight: 600;
  }

  .view {
    min-width: 0;
  }

  .notice {
    margin: 12px 20px 0;
  }

  .drop-overlay {
    position: fixed;
    inset: 0;
    z-index: 100;
    display: grid;
    place-items: center;
    background: color-mix(in srgb, var(--bg) 70%, transparent);
    backdrop-filter: blur(3px);
    pointer-events: none;
  }

  .drop-overlay-card {
    padding: 28px 40px;
    border: 2px dashed var(--accent);
    border-radius: 14px;
    background: var(--surface);
    font-size: 18px;
    font-weight: 600;
    color: var(--accent);
  }

  @media (max-width: 760px) {
    .workspace {
      grid-template-columns: 1fr;
      grid-template-rows: auto 1fr;
    }
  }
</style>
