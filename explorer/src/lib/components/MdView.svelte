<script lang="ts">
  import { Trajectory } from 'matterviz/trajectory';
  import type { MdGeomFrame } from 'castep-outputs-wasm';
  import { mdGeomFramesToTrajectory } from '../adapters/trajectory';
  import type { TrajectoryBundle } from '../adapters/trajectory';
  import type { SeedGroup } from '../types';

  let { group }: { group: SeedGroup } = $props();

  const entry = $derived(group.files.find((f) => f.format === 'md' && f.status === 'ready' && f.parsed));
  const pending = $derived(group.files.find((f) => f.format === 'md' && f.status === 'parsing'));

  type Result =
    | { ok: true; bundle: TrajectoryBundle; total: number }
    | { ok: false; error: string };

  const result = $derived.by((): Result | null => {
    if (!entry) return null;
    const frames = entry.parsed as MdGeomFrame[];
    try {
      const bundle = mdGeomFramesToTrajectory(frames, 'md');
      return { ok: true, bundle, total: frames.length };
    } catch (err) {
      return { ok: false, error: err instanceof Error ? err.message : String(err) };
    }
  });
</script>

{#if !entry}
  {#if pending}
    <div class="empty">Parsing {pending.filename}… {pending.progress?.frames ?? 0} frames so far</div>
  {:else}
    <div class="empty">No .md file in this seed.</div>
  {/if}
{:else if result && !result.ok}
  <div class="banner banner-error">Could not build trajectory: {result.error}</div>
{:else if result?.ok}
  {@const skipped = result.total - result.bundle.frames.length}
  <div class="stats">
    <div class="stat">
      <div class="stat-label">Frames</div>
      <div class="stat-value">{result.bundle.frames.length}</div>
    </div>
    <div class="stat">
      <div class="stat-label">Source file</div>
      <div class="stat-value">{entry.filename}</div>
    </div>
    {#if skipped > 0}
      <div class="stat">
        <div class="stat-label">Skipped</div>
        <div class="stat-value">{skipped} incomplete</div>
      </div>
    {/if}
  </div>

  <div class="viewer md-viewer">
    <Trajectory trajectory={result.bundle.run} allow_file_drop={false} />
  </div>
{/if}

<style>
  .md-viewer {
    height: 680px;
  }
</style>
