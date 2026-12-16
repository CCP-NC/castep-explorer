<script lang="ts" module>
  import type { CastepFormat } from '../types';

  export const SUPPORTED_FORMATS: readonly CastepFormat[] = [
    'castep', 'geom', 'md', 'phonon', 'phonon_dos', 'bands', 'pdos_bin', 'cell', 'param',
    'den_fmt', 'pot_fmt', 'elf_fmt', 'chdiff_fmt', 'elastic', 'magres', 'efield',
    'tddft', 'ts', 'hug', 'xrd_sf', 'epme', 'epme_bin', 'cst_esp', 'err',
  ];

  function readBatch(reader: FileSystemDirectoryReader): Promise<FileSystemEntry[]> {
    return new Promise((resolve, reject) => reader.readEntries(resolve, reject));
  }

  async function walkEntry(entry: FileSystemEntry): Promise<File[]> {
    if (entry.name.startsWith('.')) return [];
    if (entry.isFile) {
      const file = entry as FileSystemFileEntry;
      return [await new Promise<File>((resolve, reject) => file.file(resolve, reject))];
    }
    const reader = (entry as FileSystemDirectoryEntry).createReader();
    const children: FileSystemEntry[] = [];
    for (let batch = await readBatch(reader); batch.length > 0; batch = await readBatch(reader)) {
      children.push(...batch);
    }
    return (await Promise.all(children.map(walkEntry))).flat();
  }

  /**
   * Collect the files of a drop, descending into dropped folders. `webkitGetAsEntry` is read
   * synchronously, so call this from inside the drop event handler.
   */
  export async function filesFromDataTransfer(dataTransfer: DataTransfer): Promise<File[]> {
    const roots = [...dataTransfer.items]
      .map((item) => (item.kind === 'file' ? item.webkitGetAsEntry() : null))
      .filter((entry): entry is FileSystemEntry => entry !== null);
    if (roots.length === 0) return [...dataTransfer.files];
    return (await Promise.all(roots.map(walkEntry))).flat();
  }
</script>

<script lang="ts">
  import { SAMPLE_BUNDLES } from '../seed-grouper';

  interface Props {
    onFiles: (files: File[]) => void;
    onLoadSample: (bundleId: string) => void;
    loadingSample?: string | null;
  }

  let { onFiles, onLoadSample, loadingSample = null }: Props = $props();

  let dragOver = $state(false);
  let fileInput: HTMLInputElement | undefined;
  let folderInput: HTMLInputElement | undefined;

  function onDragOver(event: DragEvent) {
    event.preventDefault();
    dragOver = true;
  }

  async function onDrop(event: DragEvent) {
    event.preventDefault();
    dragOver = false;
    if (!event.dataTransfer) return;
    onFiles(await filesFromDataTransfer(event.dataTransfer));
  }

  function onPicked(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    const files = [...(input.files ?? [])];
    input.value = '';
    if (files.length > 0) onFiles(files);
  }
</script>

<div class="landing-inner">
  <section class="hero">
    <div
      class="dropzone"
      class:active={dragOver}
      role="region"
      aria-label="File drop area"
      ondragover={onDragOver}
      ondragleave={() => (dragOver = false)}
      ondrop={onDrop}
    >
      <svg class="drop-icon" viewBox="0 0 48 48" aria-hidden="true">
        <path d="M24 6v24m0 0-9-9m9 9 9-9" />
        <path d="M8 30v8a4 4 0 0 0 4 4h24a4 4 0 0 0 4-4v-8" />
      </svg>
      <p class="drop-title">Drop CASTEP files or a calculation folder</p>
      <p class="muted small">Files sharing a seed name are grouped together.</p>
      <div class="drop-actions">
        <button class="btn btn-primary" onclick={() => fileInput?.click()}>Open files</button>
        <button class="btn" onclick={() => folderInput?.click()}>Open folder</button>
      </div>
      <input bind:this={fileInput} class="visually-hidden" type="file" multiple onchange={onPicked} />
      <input
        bind:this={folderInput}
        class="visually-hidden"
        type="file"
        multiple
        webkitdirectory
        onchange={onPicked}
      />
    </div>

    <ul class="formats" aria-label="Supported formats">
      {#each SUPPORTED_FORMATS as format (format)}
        <li class="pill">.{format}</li>
      {/each}
    </ul>
  </section>

  <section class="samples">
    <h2 class="section-title">Samples</h2>
    <div class="sample-grid">
      {#each SAMPLE_BUNDLES as bundle (bundle.id)}
        <button
          class="card sample"
          disabled={loadingSample !== null}
          onclick={() => onLoadSample(bundle.id)}
        >
          <span class="sample-title">
            {bundle.label}
            {#if loadingSample === bundle.id}<span class="muted small"> (loading…)</span>{/if}
          </span>
          <span class="muted small">{bundle.description}</span>
          <span class="sample-files mono">{bundle.files.join(' · ')}</span>
        </button>
      {/each}
    </div>
  </section>
</div>

<style>
  .landing-inner {
    width: 100%;
    max-width: 960px;
    margin: 0 auto;
    padding: 28px 20px;
    display: flex;
    flex-direction: column;
    gap: 24px;
  }

  .hero {
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 10px;
    padding: 24px;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .dropzone {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    padding: 36px 20px;
    border: 1.5px dashed var(--border);
    border-radius: 12px;
    background: var(--surface-2);
    text-align: center;
    transition: border-color 0.15s, background 0.15s;
  }

  .dropzone.active {
    border-color: var(--accent);
    background: var(--accent-soft);
  }

  .drop-icon {
    width: 44px;
    height: 44px;
    fill: none;
    stroke: var(--accent);
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
    margin-bottom: 4px;
  }

  .drop-title {
    font-size: 16px;
    font-weight: 600;
  }

  .drop-actions {
    display: flex;
    gap: 10px;
    margin-top: 10px;
  }

  .formats {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .samples .section-title {
    margin-bottom: 12px;
  }

  .sample-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
    gap: 12px;
  }

  .sample {
    display: flex;
    flex-direction: column;
    gap: 6px;
    text-align: left;
    cursor: pointer;
    transition: border-color 0.15s, transform 0.15s;
  }

  .sample:hover:not(:disabled) {
    border-color: var(--accent);
    transform: translateY(-1px);
  }

  .sample:disabled {
    cursor: wait;
    opacity: 0.6;
  }

  .sample-title {
    font-weight: 600;
  }

  .sample-files {
    color: var(--text-muted);
    font-size: 11px;
    overflow-wrap: anywhere;
  }
</style>
