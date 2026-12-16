<script lang="ts">
  import type { CastepRun, ErrData, MdGeomFrame, ScfCycle } from 'castep-outputs-wasm'
  import { Trajectory } from 'matterviz/trajectory'
  import { StructureDiff } from 'matterviz/structure-diff'
  import { ScatterPlot } from 'matterviz/plot'
  import type { AxisConfig, DataSeries, RefLine, ScatterHandlerEvent } from 'matterviz/plot'
  import {
    castepGeomOptToTrajectory,
    mdGeomFramesToTrajectory,
    type TrajectoryBundle,
  } from '../adapters/trajectory'
  import { analyzeGeomOpt } from '../diagnostics/geom-opt'
  import type { DiagnosticSeverity, GeomStepMetrics } from '../diagnostics/geom-opt'
  import type { ParsedFileEntry, SeedGroup } from '../types'

  let {
    group,
    onLoadFullScf,
  }: {
    group: SeedGroup
    onLoadFullScf?: (entry: ParsedFileEntry) => Promise<void>
  } = $props()

  const MAX_STEP_BUTTONS = 12
  const COLORS = { energy: '#4c8bf5', dE: '#8e6bd8', force: '#e5694b', disp: '#2aa6a0', stress: '#d9a31f' }
  const TOL_COLOR = '#2e9e5b'
  const FILL_STYLE = '--scatter-width: 100%; --scatter-height: 100%'

  // ---------------------------------------------------------------------------
  // Input extraction
  // ---------------------------------------------------------------------------

  /** `entry.parsed` is the bare payload; tolerate a `{ format, data }` envelope too. */
  function payload<T>(entry: ParsedFileEntry): T | undefined {
    const parsed = entry.parsed
    if (parsed && typeof parsed === 'object' && !Array.isArray(parsed) && 'format' in parsed && 'data' in parsed) {
      return parsed.data as T
    }
    return parsed as T | undefined
  }

  const geomEntry = $derived(
    group.files.find((f) => f.format === 'geom' && f.status === 'ready' && Array.isArray(payload(f))),
  )
  const castepEntries = $derived(
    group.files.filter((f) => f.format === 'castep' && f.status === 'ready' && Array.isArray(payload(f))),
  )
  const castepEntry = $derived(group.files.find((f) => f.format === 'castep'))
  const geomFrames = $derived(geomEntry ? (payload<MdGeomFrame[]>(geomEntry) ?? []) : [])
  const castepRuns = $derived(castepEntries.flatMap((f) => payload<CastepRun[]>(f) ?? []))
  const errData = $derived.by(() => {
    const entry = group.files.find((f) => f.format === 'err' && f.parsed)
    return entry ? payload<ErrData>(entry) : undefined
  })
  const parseWarnings = $derived(
    group.files.flatMap((f) => f.warnings.map((w) => ({ line: w.line, message: w.message }))),
  )

  const analysis = $derived(analyzeGeomOpt({ geomFrames, castepRuns, errData, parseWarnings }))

  const trajectoryResult = $derived.by((): { bundle: TrajectoryBundle | null; source: 'geom' | 'castep' | null; error?: string } => {
    let error: string | undefined
    if (geomFrames.length) {
      try {
        return { bundle: mdGeomFramesToTrajectory(geomFrames, 'geom'), source: 'geom' }
      } catch (e) {
        error = e instanceof Error ? e.message : String(e)
      }
    }
    const run = castepRuns.find((r) => r?.geom_opt?.iterations?.length)
    if (run) {
      try {
        const bundle = castepGeomOptToTrajectory(run)
        if (bundle) return { bundle, source: 'castep' }
      } catch (e) {
        error ??= e instanceof Error ? e.message : String(e)
      }
    }
    return { bundle: null, source: null, error }
  })
  const bundle = $derived(trajectoryResult.bundle)
  const frameSteps = $derived((bundle?.frames ?? []).map((f, i) => f.step ?? i))

  // ---------------------------------------------------------------------------
  // Step selection (analysis step index is the single source of truth)
  // ---------------------------------------------------------------------------

  let requestedStep = $state<number | null>(null)
  let viewMode = $state<'trajectory' | 'diff'>('trajectory')
  let relativeEnergy = $state(false)
  let showAllSteps = $state<Record<string, boolean>>({})
  let loadingScf = $state(false)
  let scfError = $state<string | null>(null)

  const lastStep = $derived(Math.max(0, analysis.steps.length - 1))
  const currentStepIdx = $derived(Math.min(Math.max(0, requestedStep ?? lastStep), lastStep))
  const cur = $derived<GeomStepMetrics | undefined>(analysis.steps[currentStepIdx])

  function selectStep(step: number) {
    if (Number.isFinite(step)) requestedStep = Math.min(Math.max(0, Math.round(step)), lastStep)
  }

  function nearestFrameIdx(step: number): number {
    let best = 0
    for (let i = 0; i < frameSteps.length; i++) {
      if (Math.abs(frameSteps[i] - step) < Math.abs(frameSteps[best] - step)) best = i
    }
    return best
  }
  const trajFrameIdx = $derived(nearestFrameIdx(currentStepIdx))
  function setTrajFrameIdx(idx: number) {
    const step = frameSteps[idx]
    if (step !== undefined) selectStep(step)
  }

  const referenceStructure = $derived(bundle?.frames[0]?.structure)
  const targetStructure = $derived(bundle?.frames[trajFrameIdx]?.structure)

  // ---------------------------------------------------------------------------
  // Header
  // ---------------------------------------------------------------------------

  const hasError = $derived(analysis.issues.some((i) => i.severity === 'error'))
  const warningCount = $derived(analysis.issues.filter((i) => i.severity === 'warning').length)
  const status = $derived(
    analysis.converged
      ? { label: 'Converged', tone: 'success' }
      : hasError
        ? { label: 'Issues Detected', tone: 'error' }
        : { label: 'Not Converged', tone: 'warning' },
  )
  const stressActive = $derived(analysis.steps.some((s) => typeof s.convergedFlags?.stress === 'boolean'))

  function sci(x: number | undefined, digits = 2): string {
    if (x === undefined || !Number.isFinite(x)) return 'n/a'
    if (x === 0) return '0'
    const abs = Math.abs(x)
    return abs < 1e-2 || abs >= 1e5 ? x.toExponential(digits) : x.toPrecision(digits + 1)
  }
  function fixed(x: number | undefined, digits = 4): string {
    return x === undefined || !Number.isFinite(x) ? 'n/a' : x.toFixed(digits)
  }
  function signed(x: number | undefined, digits = 3): string {
    if (x === undefined || !Number.isFinite(x)) return 'n/a'
    return `${x > 0 ? '+' : ''}${Math.abs(x) < 1e-2 && x !== 0 ? x.toExponential(2) : x.toFixed(digits)}`
  }

  const kpis = $derived.by(() => {
    const s = analysis.summary
    const items: Array<{ label: string; value: string; unit?: string; tone?: string }> = [
      { label: 'Steps', value: String(s.totalSteps) },
      { label: 'ΔE', value: signed(s.deltaEnergyEv, 4), unit: 'eV' },
      {
        label: 'Final |F|max',
        value: sci(s.finalFMaxEvAng),
        unit: 'eV/Å',
        tone: s.finalFMaxEvAng !== undefined ? (s.finalFMaxEvAng <= analysis.tolerances.forceEvAng ? 'success' : 'warning') : undefined,
      },
    ]
    if (stressActive && s.finalSMaxGpa !== undefined) {
      items.push({
        label: 'Final S max',
        value: sci(s.finalSMaxGpa),
        unit: 'GPa',
        tone: s.finalSMaxGpa <= analysis.tolerances.stressGpa ? 'success' : 'warning',
      })
    }
    if (s.volumeChangePct !== undefined) items.push({ label: 'Volume Δ', value: `${signed(s.volumeChangePct, 2)}`, unit: '%' })
    items.push({ label: 'Minimiser', value: analysis.minimiser ?? 'n/a' })
    return items
  })

  const SEVERITY_LABEL: Record<DiagnosticSeverity, string> = {
    error: 'Error',
    warning: 'Warning',
    info: 'Info',
    success: 'OK',
  }

  // ---------------------------------------------------------------------------
  // Plots
  // ---------------------------------------------------------------------------

  interface PlotCard {
    key: string
    title: string
    series: DataSeries[]
    y_axis: AxisConfig
    ref_lines: RefLine[]
  }

  function collect(
    accessor: (s: GeomStepMetrics) => number | undefined,
    opts: { abs?: boolean; positive?: boolean } = {},
  ): { x: number[]; y: number[] } {
    const x: number[] = []
    const y: number[] = []
    for (const s of analysis.steps) {
      let v = accessor(s)
      if (v === undefined || !Number.isFinite(v)) continue
      if (opts.abs) v = Math.abs(v)
      if (opts.positive && v <= 0) continue
      x.push(s.step)
      y.push(v)
    }
    return { x, y }
  }

  function logCard(
    key: string,
    title: string,
    label: string,
    unit: string,
    color: string,
    accessor: (s: GeomStepMetrics) => number | undefined,
    tolerance: number,
  ): PlotCard | null {
    const { x, y } = collect(accessor, { abs: true, positive: true })
    if (!y.length) return null
    const lo = Math.min(...y, tolerance) / 3
    const hi = Math.max(...y, tolerance) * 3
    return {
      key,
      title,
      series: [{ x, y, label, markers: 'line+points', line_style: { color, width: 1.8 }, point_style: { fill: color, radius: 3.5 } }],
      y_axis: { label: `${label} (${unit})`, scale_type: 'log', range: [lo, hi], format: '.0e' },
      ref_lines: [
        {
          type: 'horizontal',
          y: tolerance,
          label: 'Tolerance',
          show_in_legend: false,
          style: { color: TOL_COLOR, width: 1.5, dash: '6 4', opacity: 0.95 },
          annotation: { text: `tol ${sci(tolerance, 1)}`, position: 'end', side: 'above', color: TOL_COLOR },
        },
      ],
    }
  }

  const plots = $derived.by((): PlotCard[] => {
    const out: PlotCard[] = []
    const energyOf = (s: GeomStepMetrics) => s.enthalpyEv ?? s.energyEv
    const energy = collect(energyOf)
    if (energy.y.length) {
      const ref = relativeEnergy ? energy.y[energy.y.length - 1] : 0
      const y = energy.y.map((v) => v - ref)
      const isEnthalpy = analysis.steps.some((s) => s.enthalpyEv !== undefined)
      const name = isEnthalpy ? 'Enthalpy' : 'Total energy'
      out.push({
        key: 'energy',
        title: `${name} vs step`,
        series: [
          { x: energy.x, y, label: name, markers: 'line+points', line_style: { color: COLORS.energy, width: 1.8 }, point_style: { fill: COLORS.energy, radius: 3.5 } },
        ],
        y_axis: { label: relativeEnergy ? `${name} − final (eV)` : `${name} (eV)`, format: relativeEnergy ? '.2e' : '.4~f' },
        ref_lines: [],
      })
    }
    const tol = analysis.tolerances
    const cards = [
      logCard('de', '|ΔE| / ion vs step', '|ΔE| / ion', 'eV', COLORS.dE, (s) => s.dEPerIonEv, tol.energyEvPerIon),
      logCard('force', '|F|max vs step', '|F|max', 'eV/Å', COLORS.force, (s) => s.fMaxEvAng, tol.forceEvAng),
      logCard('disp', '|ΔR|max vs step', '|ΔR|max', 'Å', COLORS.disp, (s) => s.dRMaxAng, tol.dispAng),
      stressActive ? logCard('stress', 'S max vs step', 'S max', 'GPa', COLORS.stress, (s) => s.sMaxGpa, tol.stressGpa) : null,
    ]
    for (const c of cards) if (c) out.push(c)
    return out
  })

  const stepXAxis: AxisConfig = { label: 'Step', integer: true, format: 'd' }
  const hoverConfig = { threshold_px: 28, click_threshold_px: 28 }

  function onPointClick(e: ScatterHandlerEvent) {
    selectStep(e.x)
  }

  // ---------------------------------------------------------------------------
  // SCF / line-search inspector
  // ---------------------------------------------------------------------------

  function scfSeries(cycles: ScfCycle[] | undefined, pick: (c: ScfCycle) => number | null | undefined, label: string, color: string) {
    const x: number[] = []
    const y: number[] = []
    cycles?.forEach((c, i) => {
      const v = pick(c)
      if (typeof v === 'number' && Number.isFinite(v) && v !== 0) {
        x.push(i + 1)
        y.push(Math.abs(v))
      }
    })
    if (!y.length) return null
    const series: DataSeries = {
      x,
      y,
      label,
      markers: 'line+points',
      line_style: { color, width: 1.8 },
      point_style: { fill: color, radius: 3.5 },
    }
    return series
  }

  const scfGain = $derived(scfSeries(cur?.scfCycles, (c) => c.energy_gain, '|energy gain|', COLORS.energy))
  const scfResidual = $derived(scfSeries(cur?.scfCycles, (c) => c.density_residual, 'density residual', COLORS.disp))

  const needsFullScf = $derived(!!castepEntry && !castepEntry.fullScfLoaded && !!onLoadFullScf)

  async function loadFullScf() {
    if (!castepEntry || !onLoadFullScf || loadingScf) return
    loadingScf = true
    scfError = null
    try {
      await onLoadFullScf(castepEntry)
    } catch (e) {
      scfError = e instanceof Error ? e.message : String(e)
    } finally {
      loadingScf = false
    }
  }

  function flagClass(flag: boolean | undefined): string {
    return flag === undefined ? '' : flag ? 'ok' : 'bad'
  }
  const worstAtom = $derived(
    cur?.maxForceAtomIdx !== undefined ? `${cur.maxForceSpecies ?? '?'} #${cur.maxForceAtomIdx + 1}` : 'n/a',
  )
</script>

<div class="geom-view">
  <!-- Status + KPIs -->
  <header class="card header">
    <div class="status-row">
      <span class="pill {status.tone}">{status.label}</span>
      {#if analysis.converged && (warningCount > 0 || hasError)}
        <span class="muted small">{hasError ? 'with errors' : `${warningCount} warning${warningCount === 1 ? '' : 's'}`}</span>
      {/if}
      <span class="muted small seed">{group.seed} · {analysis.nAtoms} ion{analysis.nAtoms === 1 ? '' : 's'} · tolerances from {analysis.tolerances.source === 'castep' ? 'CASTEP output' : 'CASTEP defaults'}</span>
    </div>
    <dl class="kpis">
      {#each kpis as kpi}
        <div class="kpi {kpi.tone ?? ''}">
          <dt>{kpi.label}</dt>
          <dd>{kpi.value}{#if kpi.unit}<span class="unit"> {kpi.unit}</span>{/if}</dd>
        </div>
      {/each}
    </dl>

    {#if analysis.issues.length}
      <ul class="issues">
        {#each analysis.issues as issue (issue.id)}
          {@const steps = issue.steps ?? []}
          {@const expanded = showAllSteps[issue.id]}
          <li class="issue {issue.severity}">
            <div class="issue-head">
              <span class="badge {issue.severity}">{SEVERITY_LABEL[issue.severity]}</span>
              <strong>{issue.title}</strong>
            </div>
            <p class="issue-summary">{issue.summary}</p>
            {#if issue.suggestion}
              <p class="issue-suggestion"><span class="muted">Suggestion:</span> {issue.suggestion}</p>
            {/if}
            {#if steps.length}
              <div class="step-buttons">
                {#each expanded ? steps : steps.slice(0, MAX_STEP_BUTTONS) as step}
                  <button type="button" class="step-btn" class:active={step === currentStepIdx} onclick={() => selectStep(step)}>
                    Step {step}
                  </button>
                {/each}
                {#if steps.length > MAX_STEP_BUTTONS}
                  <button type="button" class="step-btn more" onclick={() => (showAllSteps[issue.id] = !expanded)}>
                    {expanded ? 'show fewer' : `+${steps.length - MAX_STEP_BUTTONS} more`}
                  </button>
                {/if}
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  </header>

  {#if analysis.steps.length}
    <!-- Step scrubber -->
    <div class="card scrubber">
      <button type="button" class="icon-btn" aria-label="Previous step" disabled={currentStepIdx <= 0} onclick={() => selectStep(currentStepIdx - 1)}>◀</button>
      <input
        type="range"
        min="0"
        max={lastStep}
        step="1"
        value={currentStepIdx}
        aria-label="Optimisation step"
        oninput={(e) => selectStep(e.currentTarget.valueAsNumber)}
      />
      <button type="button" class="icon-btn" aria-label="Next step" disabled={currentStepIdx >= lastStep} onclick={() => selectStep(currentStepIdx + 1)}>▶</button>
      <span class="step-readout">Step <strong>{currentStepIdx}</strong> / {lastStep}</span>
    </div>

    <div class="main-grid">
      <!-- 3D structure -->
      <section class="card pane structure-pane">
        <div class="pane-head">
          <h3>Structure</h3>
          <div class="seg" role="tablist" aria-label="Structure view">
            <button type="button" role="tab" aria-selected={viewMode === 'trajectory'} class:active={viewMode === 'trajectory'} onclick={() => (viewMode = 'trajectory')}>Trajectory</button>
            <button type="button" role="tab" aria-selected={viewMode === 'diff'} class:active={viewMode === 'diff'} onclick={() => (viewMode = 'diff')} disabled={!bundle}>Initial vs Step</button>
          </div>
        </div>
        <div class="viewer">
          {#if !bundle}
            <div class="empty">
              {trajectoryResult.error ?? 'No structures could be built from the .geom or .castep data.'}
            </div>
          {:else if viewMode === 'trajectory'}
            {#key bundle}
              <Trajectory
                trajectory={bundle.run}
                bind:current_step_idx={() => trajFrameIdx, setTrajFrameIdx}
                display_mode="structure"
                style="height: 100%"
              />
            {/key}
          {:else if referenceStructure && targetStructure}
            <StructureDiff reference={referenceStructure} target={targetStructure} style="height: 100%" />
          {/if}
        </div>
        {#if viewMode === 'diff' && bundle}
          <p class="diff-caption muted small">Frame 0 → step {currentStepIdx}</p>
        {/if}
        {#if cur}
          <div class="metrics-strip" aria-label="Current step metrics">
            <span><em>E</em> {fixed(cur.enthalpyEv ?? cur.energyEv, 4)} eV</span>
            <span class={flagClass(cur.convergedFlags?.energy)}><em>|ΔE|/ion</em> {sci(cur.dEPerIonEv === undefined ? undefined : Math.abs(cur.dEPerIonEv))} eV</span>
            <span class={flagClass(cur.convergedFlags?.force)}><em>|F|max</em> {sci(cur.fMaxEvAng)} eV/Å</span>
            <span><em>worst</em> {worstAtom}</span>
            <span class={flagClass(cur.convergedFlags?.disp)}><em>|ΔR|max</em> {sci(cur.dRMaxAng)} Å</span>
            {#if stressActive}
              <span class={flagClass(cur.convergedFlags?.stress)}><em>S max</em> {sci(cur.sMaxGpa)} GPa</span>
            {/if}
            <span><em>V</em> {fixed(cur.volumeAng3, 3)} Å³</span>
          </div>
        {/if}
      </section>

      <!-- Convergence plots -->
      <section class="card pane plots-pane">
        <div class="pane-head">
          <h3>Convergence</h3>
          <label class="check small muted">
            <input type="checkbox" bind:checked={relativeEnergy} /> energy relative to final
          </label>
        </div>
        <div class="plots">
          {#each plots as plot (plot.key)}
            <div class="plot-card">
              <div class="plot-title">{plot.title}</div>
              <div class="plot-box">
                <ScatterPlot
                  series={plot.series}
                  x_axis={stepXAxis}
                  y_axis={plot.y_axis}
                  ref_lines={plot.ref_lines}
                  current_x_value={currentStepIdx}
                  show_legend={false}
                  hover_config={hoverConfig}
                  on_point_click={onPointClick}
                  style={FILL_STYLE}
                />
              </div>
            </div>
          {/each}
          {#if !plots.length}
            <div class="empty">No per-step convergence data available.</div>
          {/if}
        </div>
      </section>
    </div>

    <!-- SCF & line search -->
    <section class="card scf-panel">
      <div class="pane-head">
        <h3>Step {currentStepIdx} · SCF &amp; line search</h3>
        {#if needsFullScf}
          <button type="button" class="action-btn" disabled={loadingScf} onclick={loadFullScf}>
            {#if loadingScf}<span class="spinner" aria-hidden="true"></span> Loading SCF cycles…{:else}Load Full SCF Cycles from .castep{/if}
          </button>
        {/if}
      </div>
      {#if scfError}
        <p class="issue-summary error-text">Failed to load SCF cycles: {scfError}</p>
      {/if}

      <div class="scf-meta">
        {#if cur?.scfCount !== undefined}
          <span class="chip">{cur.scfCount} SCF cycle{cur.scfCount === 1 ? '' : 's'}</span>
          {#if cur.scfConverged !== undefined}
            <span class="chip {cur.scfConverged ? 'success' : 'error'}">{cur.scfConverged ? 'SCF converged' : 'SCF not converged'}</span>
          {/if}
          {#if cur.scfOscillating}<span class="chip warning">density residual oscillating</span>{/if}
        {/if}
        {#if cur?.trialLambdas?.length}
          <span class="lambda-label muted small">BFGS trial λ:</span>
          {#each cur.trialLambdas as lambda, i}
            <span class="chip mono">λ{i + 1} = {sci(lambda, 3)}</span>
          {/each}
        {/if}
      </div>

      {#if scfGain || scfResidual}
        <div class="scf-plots">
          {#each [{ s: scfGain, title: '|Energy gain| per SCF cycle', label: '|ΔE| (eV/atom)' }, { s: scfResidual, title: 'Density residual per SCF cycle', label: 'residual' }] as p}
            {#if p.s}
              <div class="plot-card">
                <div class="plot-title">{p.title}</div>
                <div class="plot-box short">
                  <ScatterPlot
                    series={[p.s]}
                    x_axis={{ label: 'SCF iteration', integer: true, format: 'd' }}
                    y_axis={{ label: p.label, scale_type: 'log', format: '.0e' }}
                    show_legend={false}
                    style={FILL_STYLE}
                  />
                </div>
              </div>
            {/if}
          {/each}
        </div>
      {:else if cur?.scfCycles === undefined}
        <p class="muted small">
          No SCF cycle data for this step.
          {#if castepEntry}
            {needsFullScf ? 'Load the full .castep SCF tables to inspect per-cycle convergence.' : ''}
          {:else}
            Add the matching .castep file to inspect per-cycle SCF convergence and line-search trials.
          {/if}
        </p>
      {/if}
    </section>
  {/if}
</div>

<style>
  .geom-view {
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
  .mono {
    font-variant-numeric: tabular-nums;
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  }

  /* Header */
  .status-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 10px;
  }
  .seed {
    margin-left: auto;
  }
  .pill {
    display: inline-flex;
    align-items: center;
    padding: 3px 12px;
    border-radius: 999px;
    font-weight: 600;
    font-size: 0.85rem;
    border: 1px solid currentColor;
  }
  .pill.success,
  .badge.success,
  .chip.success {
    color: var(--success, #2e9e5b);
    background: color-mix(in srgb, var(--success, #2e9e5b) 14%, transparent);
  }
  .pill.warning,
  .badge.warning,
  .chip.warning {
    color: var(--warning, #d9a31f);
    background: color-mix(in srgb, var(--warning, #d9a31f) 14%, transparent);
  }
  .pill.error,
  .badge.error,
  .chip.error {
    color: var(--danger, #e5534b);
    background: color-mix(in srgb, var(--danger, #e5534b) 14%, transparent);
  }
  .badge.info {
    color: var(--accent, #4c8bf5);
    background: color-mix(in srgb, var(--accent, #4c8bf5) 14%, transparent);
  }
  .kpis {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(120px, 1fr));
    gap: 8px;
    margin: 12px 0 0;
  }
  .kpi {
    background: var(--bg, #0f1115);
    border: 1px solid var(--border, #2a2f3a);
    border-radius: 8px;
    padding: 8px 10px;
  }
  .kpi dt {
    font-size: 0.7rem;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-muted, #8b93a3);
  }
  .kpi dd {
    margin: 2px 0 0;
    font-size: 1.05rem;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    overflow-wrap: anywhere;
  }
  .kpi.success dd {
    color: var(--success, #2e9e5b);
  }
  .kpi.warning dd {
    color: var(--warning, #d9a31f);
  }
  .unit {
    font-size: 0.75rem;
    font-weight: 400;
    color: var(--text-muted, #8b93a3);
  }

  /* Issues */
  .issues {
    list-style: none;
    padding: 0;
    margin: 12px 0 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(320px, 1fr));
    gap: 8px;
  }
  .issue {
    border: 1px solid var(--border, #2a2f3a);
    border-left-width: 4px;
    border-radius: 8px;
    padding: 8px 10px;
    background: var(--bg, #0f1115);
  }
  .issue.error {
    border-left-color: var(--danger, #e5534b);
  }
  .issue.warning {
    border-left-color: var(--warning, #d9a31f);
  }
  .issue.info {
    border-left-color: var(--accent, #4c8bf5);
  }
  .issue.success {
    border-left-color: var(--success, #2e9e5b);
  }
  .badge {
    display: inline-block;
    padding: 1px 8px;
    border-radius: 999px;
    font-size: 0.7rem;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.03em;
    margin-right: 8px;
  }
  .badge.success {
    color: var(--success, #2e9e5b);
  }
  .issue-summary,
  .issue-suggestion {
    margin: 6px 0 0;
    line-height: 1.4;
  }
  .issue-suggestion {
    font-size: 0.85rem;
  }
  .error-text {
    color: var(--danger, #e5534b);
  }
  .step-buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    margin-top: 8px;
  }
  .step-btn {
    font: inherit;
    font-size: 0.75rem;
    padding: 2px 8px;
    border-radius: 6px;
    border: 1px solid var(--border, #2a2f3a);
    background: var(--surface, #181b22);
    color: var(--text, #e6e8ec);
    cursor: pointer;
  }
  .step-btn:hover {
    border-color: var(--accent, #4c8bf5);
  }
  .step-btn.active {
    background: var(--accent, #4c8bf5);
    border-color: var(--accent, #4c8bf5);
    color: #fff;
  }
  .step-btn.more {
    border-style: dashed;
    color: var(--text-muted, #8b93a3);
  }

  /* Scrubber */
  .scrubber {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 14px;
  }
  .scrubber input[type='range'] {
    flex: 1;
    min-width: 0;
    accent-color: var(--accent, #4c8bf5);
  }
  .step-readout {
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .icon-btn {
    font: inherit;
    font-size: 0.7rem;
    width: 28px;
    height: 28px;
    border-radius: 6px;
    border: 1px solid var(--border, #2a2f3a);
    background: var(--bg, #0f1115);
    color: var(--text, #e6e8ec);
    cursor: pointer;
  }
  .icon-btn:disabled {
    opacity: 0.4;
    cursor: default;
  }

  /* Main grid */
  .main-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 12px;
    align-items: start;
  }
  @media (max-width: 1000px) {
    .main-grid {
      grid-template-columns: minmax(0, 1fr);
    }
  }
  .pane-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    margin-bottom: 10px;
    flex-wrap: wrap;
  }
  .pane-head h3 {
    margin: 0;
    font-size: 0.95rem;
    font-weight: 600;
  }
  .seg {
    display: inline-flex;
    border: 1px solid var(--border, #2a2f3a);
    border-radius: 8px;
    overflow: hidden;
  }
  .seg button {
    font: inherit;
    font-size: 0.8rem;
    padding: 4px 12px;
    border: none;
    background: transparent;
    color: var(--text-muted, #8b93a3);
    cursor: pointer;
  }
  .seg button.active {
    background: var(--accent, #4c8bf5);
    color: #fff;
  }
  .seg button:disabled {
    opacity: 0.4;
    cursor: default;
  }
  .viewer {
    height: 460px;
    border-radius: 8px;
    overflow: hidden;
    border: 1px solid var(--border, #2a2f3a);
    background: var(--bg, #0f1115);
  }
  .empty {
    height: 100%;
    display: grid;
    place-items: center;
    padding: 16px;
    text-align: center;
    color: var(--text-muted, #8b93a3);
  }
  .diff-caption {
    margin: 6px 0 0;
  }
  .metrics-strip {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 14px;
    margin-top: 10px;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--bg, #0f1115);
    border: 1px solid var(--border, #2a2f3a);
    font-size: 0.8rem;
    font-variant-numeric: tabular-nums;
  }
  .metrics-strip em {
    font-style: normal;
    color: var(--text-muted, #8b93a3);
    margin-right: 4px;
  }
  .metrics-strip .ok {
    color: var(--success, #2e9e5b);
  }
  .metrics-strip .bad {
    color: var(--danger, #e5534b);
  }
  .check {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
  }

  /* Plots */
  .plots {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(260px, 1fr));
    gap: 10px;
  }
  .plot-card {
    border: 1px solid var(--border, #2a2f3a);
    border-radius: 8px;
    background: var(--bg, #0f1115);
    padding: 6px 8px 4px;
    min-width: 0;
  }
  .plot-title {
    font-size: 0.78rem;
    font-weight: 600;
    color: var(--text-muted, #8b93a3);
    padding: 2px 4px;
  }
  .plot-box {
    height: 220px;
    min-width: 0;
    overflow: hidden;
  }
  .plot-box.short {
    height: 200px;
  }

  /* SCF panel */
  .scf-meta {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    margin-bottom: 8px;
  }
  .chip {
    display: inline-block;
    padding: 2px 10px;
    border-radius: 999px;
    font-size: 0.78rem;
    border: 1px solid var(--border, #2a2f3a);
    background: var(--bg, #0f1115);
  }
  .scf-plots {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(300px, 1fr));
    gap: 10px;
  }
  .action-btn {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font: inherit;
    font-size: 0.82rem;
    padding: 5px 14px;
    border-radius: 8px;
    border: 1px solid var(--accent, #4c8bf5);
    background: color-mix(in srgb, var(--accent, #4c8bf5) 15%, transparent);
    color: var(--text, #e6e8ec);
    cursor: pointer;
  }
  .action-btn:hover:not(:disabled) {
    background: color-mix(in srgb, var(--accent, #4c8bf5) 30%, transparent);
  }
  .action-btn:disabled {
    opacity: 0.7;
    cursor: progress;
  }
  .spinner {
    width: 12px;
    height: 12px;
    border-radius: 50%;
    border: 2px solid currentColor;
    border-right-color: transparent;
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .spinner {
      animation-duration: 2.4s;
    }
  }
</style>
