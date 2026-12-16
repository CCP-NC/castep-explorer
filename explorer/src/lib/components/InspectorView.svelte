<script lang="ts">
  import { SvelteSet } from 'svelte/reactivity';
  import type { ElasticTensor, ErrData } from 'castep-outputs-wasm';
  import { entriesOf } from '../adapters/structure';
  import type { ParsedFileEntry, SeedGroup } from '../types';

  let { group }: { group: SeedGroup } = $props();

  const openJson = new SvelteSet<string>();

  const ready = (format: string) => group.files.filter((f) => f.format === format && f.status === 'ready');
  const errorFiles = $derived(ready('err'));
  const paramFiles = $derived(ready('param'));
  const cellFiles = $derived(ready('cell'));
  const elasticFiles = $derived(ready('elastic'));
  const otherSummaryFiles = $derived([...ready('magres'), ...ready('xrd_sf')]);
  const failedFiles = $derived(group.files.filter((f) => f.status === 'error'));
  const warnings = $derived(
    group.files.flatMap((f) => f.warnings.map((w) => ({ filename: f.filename, ...w }))),
  );

  function summarise(value: unknown): string {
    if (value === null || value === undefined) return '—';
    if (typeof value !== 'object') return String(value);
    if (value instanceof Map) return `{${value.size} keys}`;
    if (Array.isArray(value)) {
      const primitive = value.every((v) => typeof v !== 'object' || v === null);
      if (primitive && value.length <= 12) return value.map(summarise).join(' ');
      return `[${value.length} items]`;
    }
    if ('value' in value && 'unit' in value) {
      const q = value as { value: unknown; unit: string };
      return `${summarise(q.value)} ${q.unit}`;
    }
    return `{${Object.keys(value).length} keys}`;
  }

  function toJson(value: unknown): string {
    return JSON.stringify(
      value,
      (_key, v: unknown) => {
        if (v instanceof Map) return Object.fromEntries(v);
        if (typeof v === 'bigint') return v.toString();
        if (ArrayBuffer.isView(v) && v.byteLength > 8000) {
          return `[${(v as unknown as ArrayLike<number>).length} values]`;
        }
        return v;
      },
      2,
    );
  }

  function setOpen(id: string, open: boolean) {
    if (open) openJson.add(id);
    else openJson.delete(id);
  }

  function isTensor(value: unknown): value is ElasticTensor {
    return typeof value === 'object' && value !== null && Array.isArray((value as ElasticTensor).val);
  }

  const fmtNum = (x: unknown) => (typeof x === 'number' ? (Number.isInteger(x) ? String(x) : x.toFixed(5)) : String(x));
</script>

{#snippet kvTable(rows: Array<[string, unknown]>)}
  <table class="kv-table">
    <tbody>
      {#each rows as [key, value] (key)}
        <tr><th>{key}</th><td>{summarise(value)}</td></tr>
      {/each}
    </tbody>
  </table>
{/snippet}

{#each errorFiles as file (file.id)}
  {@const err = file.parsed as ErrData}
  <div class="banner banner-error error-banner">
    <strong>CASTEP reported an error in {file.filename}</strong>
    <p class="mono message">{err.message}</p>
    {#if err.stack?.length}
      <details>
        <summary class="muted small">Backtrace ({err.stack.length})</summary>
        <ol class="mono stack">
          {#each err.stack as frame, i (i)}<li>{frame}</li>{/each}
        </ol>
      </details>
    {/if}
  </div>
{/each}

{#each failedFiles as file (file.id)}
  <div class="banner banner-error">Could not parse {file.filename}: {file.error ?? 'unknown error'}</div>
{/each}

{#each paramFiles as file (file.id)}
  <section class="card block">
    <h3 class="section-title">Parameters · {file.filename}</h3>
    {@render kvTable(entriesOf(file.parsed))}
  </section>
{/each}

{#each cellFiles as file (file.id)}
  <section class="card block">
    <h3 class="section-title">Cell options · {file.filename}</h3>
    {@render kvTable(entriesOf(file.parsed))}
  </section>
{/each}

{#each elasticFiles as file (file.id)}
  <section class="card block">
    <h3 class="section-title">Elastic · {file.filename}</h3>
    {#each entriesOf(file.parsed) as [name, value] (name)}
      {#if isTensor(value)}
        <h4 class="tensor-name">{name}{value.units ? ` (${value.units})` : ''}</h4>
        <table class="kv-table tensor">
          <tbody>
            {#each value.val as row, r (r)}
              <tr>{#each row as cell, c (c)}<td>{fmtNum(cell)}</td>{/each}</tr>
            {/each}
          </tbody>
        </table>
      {:else}
        <table class="kv-table">
          <tbody><tr><th>{name}</th><td>{summarise(value)}</td></tr></tbody>
        </table>
      {/if}
    {/each}
  </section>
{/each}

{#each otherSummaryFiles as file (file.id)}
  <section class="card block">
    <h3 class="section-title">{file.format === 'magres' ? 'Magnetic resonance' : 'X-ray structure factors'} · {file.filename}</h3>
    {@render kvTable(entriesOf(file.parsed))}
  </section>
{/each}

{#if warnings.length > 0}
  <section class="card block">
    <h3 class="section-title">Parse warnings <span class="badge badge-warning">{warnings.length}</span></h3>
    <ul class="warnings">
      {#each warnings as w, i (i)}
        <li>
          <span class="badge">{w.filename}{w.line ? `:${w.line}` : ''}</span>
          <span class:warn-severity={w.severity === 'warning'}>{w.message}</span>
        </li>
      {/each}
    </ul>
  </section>
{/if}

<section class="block">
  <h3 class="section-title">Files</h3>
  {#each group.files as file (file.id)}
    {@render fileCard(file)}
  {/each}
</section>

{#snippet fileCard(file: ParsedFileEntry)}
  <details class="card file-card" ontoggle={(e) => setOpen(file.id, e.currentTarget.open)}>
    <summary class="file-summary">
      <span class="mono file-name">{file.filename}</span>
      <span class="badge badge-accent">{file.format}</span>
      <span class="badge" class:badge-error={file.status === 'error'} class:badge-success={file.status === 'ready'}>{file.status}</span>
      <span class="muted small">{(file.sizeBytes / 1024).toFixed(1)} KiB</span>
      {#if file.warnings.length > 0}
        <span class="badge badge-warning">{file.warnings.length} warn</span>
      {/if}
    </summary>
    {#if file.error}
      <p class="banner banner-error file-error">{file.error}</p>
    {/if}
    {#if openJson.has(file.id)}
      <pre class="json mono">{file.parsed === undefined ? 'No parsed data.' : toJson(file.parsed)}</pre>
    {:else}
      <p class="muted small">Expand to show the parsed JSON.</p>
    {/if}
  </details>
{/snippet}

<style>
  .block {
    margin-bottom: 14px;
  }

  .error-banner .message {
    margin: 6px 0;
    white-space: pre-wrap;
  }

  .stack {
    margin: 6px 0 0;
    padding-left: 20px;
    font-size: 12px;
  }

  .tensor-name {
    font-size: 13px;
    margin: 10px 0 4px;
  }

  .warnings {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 13px;
  }

  .warn-severity {
    color: var(--warning);
  }

  .file-card {
    margin-bottom: 8px;
    padding: 10px 14px;
  }

  .file-summary {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    cursor: pointer;
  }

  .file-name {
    font-weight: 600;
  }

  .file-error {
    margin-top: 8px;
  }

  .json {
    max-height: 480px;
    overflow: auto;
    margin: 10px 0 0;
    padding: 12px;
    border-radius: 6px;
    background: var(--pre-bg);
    border: 1px solid var(--border);
    font-size: 12px;
    white-space: pre;
  }
</style>
