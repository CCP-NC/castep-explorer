<script lang="ts">
  import { SAMPLE_BUNDLES } from '../seed-grouper';
  import type { SeedGroup } from '../types';

  interface Props {
    groups: SeedGroup[];
    selectedSeed: string | null;
    onSelectSeed: (seed: string) => void;
    onRemoveSeed: (seed: string) => void;
    onAddFiles: (files: File[]) => void;
    onLoadSample: (bundleId: string) => void;
  }

  let { groups, selectedSeed, onSelectSeed, onRemoveSeed, onAddFiles, onLoadSample }: Props = $props();

  let fileInput: HTMLInputElement | undefined;

  const summaries = $derived(
    groups.map((group) => {
      const formats = [...new Set(group.files.map((f) => f.format))].filter((f) => f !== 'unknown');
      const warnings = group.files.reduce((n, f) => n + f.warnings.length, 0);
      const errors = group.files.filter((f) => f.status === 'error' || f.format === 'err').length;
      const parsing = group.files.some((f) => f.status === 'parsing');
      return { group, formats, warnings, errors, parsing };
    }),
  );

  function onPicked(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    const files = [...(input.files ?? [])];
    input.value = '';
    if (files.length > 0) onAddFiles(files);
  }

  function onSamplePicked(event: Event) {
    const select = event.currentTarget as HTMLSelectElement;
    const bundleId = select.value;
    select.value = '';
    if (bundleId) onLoadSample(bundleId);
  }
</script>

<aside class="sidebar" aria-label="Seeds">
  <div class="sidebar-head">
    <h2 class="section-title">Seeds <span class="count">{groups.length}</span></h2>
    <div class="sidebar-actions">
      <button class="btn btn-primary btn-sm" onclick={() => fileInput?.click()}>+ Add files</button>
      <select class="sample-select" aria-label="Load a sample bundle" onchange={onSamplePicked}>
        <option value="">Samples…</option>
        {#each SAMPLE_BUNDLES as bundle (bundle.id)}
          <option value={bundle.id}>{bundle.label}</option>
        {/each}
      </select>
      <input bind:this={fileInput} class="visually-hidden" type="file" multiple onchange={onPicked} />
    </div>
  </div>

  <ul class="seed-list">
    {#each summaries as { group, formats, warnings, errors, parsing } (group.seed)}
      <li class="seed-item" class:selected={group.seed === selectedSeed}>
        <button class="seed-main" onclick={() => onSelectSeed(group.seed)}>
          <span class="seed-name mono" title={group.seed}>{group.seed}</span>
          <span class="seed-meta muted small">
            {group.files.length} {group.files.length === 1 ? 'file' : 'files'}
            {#if parsing}· parsing…{/if}
          </span>
          <span class="seed-badges">
            {#each formats as format (format)}
              <span class="badge">{format}</span>
            {/each}
            {#if errors > 0}
              <span class="badge badge-error" title="Errors in this seed">{errors} error{errors === 1 ? '' : 's'}</span>
            {/if}
            {#if warnings > 0}
              <span class="badge badge-warning" title="Parse warnings">{warnings} warn</span>
            {/if}
          </span>
        </button>
        <button
          class="icon-btn remove"
          aria-label="Remove seed {group.seed}"
          title="Remove seed"
          onclick={() => onRemoveSeed(group.seed)}
        >×</button>
      </li>
    {/each}
  </ul>

  <p class="hint muted small">Drop more files anywhere on the window.</p>
</aside>

<style>
  .sidebar {
    display: flex;
    flex-direction: column;
    min-height: 0;
    border-right: 1px solid var(--border);
    background: var(--surface);
  }

  .sidebar-head {
    padding: 14px 14px 10px;
    border-bottom: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .sidebar-head .section-title {
    margin: 0;
  }

  .count {
    font-family: var(--font-mono);
    color: var(--accent);
    margin-left: 4px;
  }

  .sidebar-actions {
    display: flex;
    gap: 6px;
    align-items: center;
  }

  .btn-sm {
    padding: 4px 10px;
    font-size: 13px;
  }

  .sample-select {
    flex: 1;
    min-width: 0;
    padding: 4px 6px;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: var(--surface-2);
    font-size: 13px;
  }

  .seed-list {
    list-style: none;
    margin: 0;
    padding: 6px;
    overflow-y: auto;
    flex: 1;
  }

  .seed-item {
    display: flex;
    align-items: flex-start;
    gap: 4px;
    border-radius: 6px;
    border: 1px solid transparent;
  }

  .seed-item:hover {
    background: var(--surface-2);
  }

  .seed-item.selected {
    background: var(--accent-soft);
    border-color: color-mix(in srgb, var(--accent) 40%, transparent);
  }

  .seed-main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 8px 8px;
    border: none;
    background: transparent;
    text-align: left;
    cursor: pointer;
  }

  .seed-name {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .seed-badges {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }

  .remove {
    margin: 6px 4px 0 0;
  }

  .hint {
    padding: 10px 14px;
    border-top: 1px solid var(--border);
  }
</style>
