<script lang="ts" module>
  import type { CastepRun, CellData } from 'castep-outputs-wasm';
  import type { Crystal } from 'matterviz/structure';
  import { castepRunToStructure, cellDataToStructure } from '../adapters/structure';
  import type { SeedGroup } from '../types';

  export interface StructureSource {
    crystal: Crystal;
    filename: string;
  }

  /** Structure of a seed: its `.cell` if present, else the best structure of its `.castep` runs. */
  export function structureFromGroup(group: SeedGroup): StructureSource | null {
    for (const file of group.files) {
      if (file.format !== 'cell' || file.status !== 'ready' || !file.parsed) continue;
      const crystal = cellDataToStructure(file.parsed as CellData);
      if (crystal) return { crystal, filename: file.filename };
    }
    for (const file of group.files) {
      if (file.format !== 'castep' || file.status !== 'ready' || !Array.isArray(file.parsed)) continue;
      for (const run of file.parsed as CastepRun[]) {
        const crystal = castepRunToStructure(run);
        if (crystal) return { crystal, filename: file.filename };
      }
    }
    return null;
  }
</script>

<script lang="ts">
  import { Structure } from 'matterviz/structure';

  let { group }: { group: SeedGroup } = $props();

  const source = $derived(structureFromGroup(group));
  const crystal = $derived(source?.crystal ?? null);

  const composition = $derived.by(() => {
    const counts = new Map<string, number>();
    for (const site of crystal?.sites ?? []) {
      const element = site.species[0]?.element;
      if (element) counts.set(element, (counts.get(element) ?? 0) + 1);
    }
    return [...counts].sort((a, b) => a[0].localeCompare(b[0]));
  });

  const cellRows = $derived.by(() => {
    const lat = crystal?.lattice;
    if (!lat) return [];
    const f = (x: number) => x.toFixed(4);
    return [
      ['a', `${f(lat.a)} Å`],
      ['b', `${f(lat.b)} Å`],
      ['c', `${f(lat.c)} Å`],
      ['α', `${lat.alpha.toFixed(2)}°`],
      ['β', `${lat.beta.toFixed(2)}°`],
      ['γ', `${lat.gamma.toFixed(2)}°`],
      ['Volume', `${lat.volume.toFixed(3)} Å³`],
    ];
  });
</script>

{#if !crystal}
  <div class="empty">No .cell file or .castep run with a usable structure in this seed.</div>
{:else}
  <div class="structure-layout">
    <div class="viewer">
      <Structure structure={crystal} />
    </div>

    <aside class="card summary">
      <h3 class="section-title">Cell</h3>
      <table class="kv-table">
        <tbody>
          {#each cellRows as [label, value] (label)}
            <tr><th>{label}</th><td>{value}</td></tr>
          {/each}
        </tbody>
      </table>

      <h3 class="section-title species-title">Species</h3>
      <table class="kv-table">
        <thead>
          <tr><th>Element</th><th>Sites</th></tr>
        </thead>
        <tbody>
          {#each composition as [element, count] (element)}
            <tr><td>{element}</td><td>{count}</td></tr>
          {/each}
        </tbody>
      </table>
      <p class="muted small source">
        {crystal.sites.length} sites · from <span class="mono">{source?.filename}</span>
      </p>
    </aside>
  </div>
{/if}

<style>
  .structure-layout {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 280px;
    gap: 14px;
    align-items: start;
  }

  .viewer {
    height: 600px;
  }

  .summary {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .species-title {
    margin-top: 10px;
  }

  .summary .kv-table th {
    width: 40%;
  }

  .source {
    margin-top: 6px;
  }

  @media (max-width: 900px) {
    .structure-layout {
      grid-template-columns: 1fr;
    }
  }
</style>
