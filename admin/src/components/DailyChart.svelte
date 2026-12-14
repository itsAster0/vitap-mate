<script lang="ts" module>
  export interface ChartSeries {
    label: string;
    tone: "accent" | "info" | "ok" | "warn" | "danger" | "neutral";
  }

  export interface ChartPoint {
    day: string;
    values: number[];
  }

  const H = 180;
  const PAD = { top: 12, right: 8, bottom: 24, left: 36 };

  function niceMax(n: number): number {
    if (n <= 4) return 4;
    const mag = 10 ** Math.floor(Math.log10(n));
    const step = [1, 2, 2.5, 5, 10].map((m) => m * mag).find((s) => s * 4 >= n) ?? mag * 10;
    return step * 4;
  }

  function shortDay(day: string): string {
    const d = new Date(`${day}T00:00:00`);
    return Number.isNaN(d.getTime()) ? day : d.toLocaleDateString(undefined, { month: "short", day: "numeric" });
  }
</script>

<script lang="ts">
  interface Props {
    label: string;
    series: ChartSeries[];
    points: ChartPoint[];
  }

  let { label, series, points }: Props = $props();

  let width = $state(0);
  let hover = $state<number | null>(null);

  const totals = $derived(points.map((p) => p.values.reduce((a, b) => a + b, 0)));
  const max = $derived(niceMax(Math.max(0, ...totals)));
  const innerW = $derived(Math.max(0, width - PAD.left - PAD.right));
  const innerH = H - PAD.top - PAD.bottom;
  const step = $derived(points.length > 0 ? innerW / points.length : 0);
  const barW = $derived(Math.max(1, step * (points.length > 60 ? 0.78 : 0.66)));
  const ticks = $derived([0, 1, 2, 3, 4].map((i) => (max / 4) * i));
  const xLabels = $derived(
    points.length === 0 ? [] : [...new Set([0, Math.floor((points.length - 1) / 2), points.length - 1])],
  );
  const grand = $derived(totals.reduce((a, b) => a + b, 0));

  const y = (v: number) => PAD.top + innerH - (v / max) * innerH;

  function onMove(e: PointerEvent) {
    const rect = (e.currentTarget as SVGSVGElement).getBoundingClientRect();
    const x = e.clientX - rect.left - PAD.left;
    const i = Math.floor(x / step);
    hover = step > 0 && i >= 0 && i < points.length ? i : null;
  }

  const tipLeft = $derived(hover === null ? 0 : PAD.left + step * hover + step / 2);
</script>

<div class="chart" bind:clientWidth={width}>
  {#if width > 0}
    <svg
      width={width}
      height={H}
      viewBox="0 0 {width} {H}"
      role="img"
      aria-label="{label}: {grand.toLocaleString()} over {points.length} days"
      onpointermove={onMove}
      onpointerleave={() => (hover = null)}
    >
      {#each ticks as t (t)}
        <line class="grid" x1={PAD.left} x2={width - PAD.right} y1={y(t)} y2={y(t)} />
        <text class="axis" x={PAD.left - 8} y={y(t)} dy="0.32em" text-anchor="end">{t.toLocaleString()}</text>
      {/each}

      {#if hover !== null}
        <rect class="band" x={PAD.left + step * hover} y={PAD.top} width={step} height={innerH} />
      {/if}

      {#each points as p, i (p.day)}
        {@const x = PAD.left + step * i + (step - barW) / 2}
        {#each p.values as v, s (s)}
          {#if v > 0}
            {@const below = p.values.slice(0, s).reduce((a, b) => a + b, 0)}
            <rect
              class="bar {series[s]?.tone ?? 'accent'}"
              class:dim={hover !== null && hover !== i}
              x={x}
              y={y(below + v)}
              width={barW}
              height={Math.max(1, y(below) - y(below + v))}
              rx={Math.min(2, barW / 3)}
            />
          {/if}
        {/each}
      {/each}

      {#each xLabels as i (i)}
        <text
          class="axis"
          x={PAD.left + step * i + step / 2}
          y={H - 6}
          text-anchor={i === 0 ? "start" : i === points.length - 1 ? "end" : "middle"}
        >
          {shortDay(points[i].day)}
        </text>
      {/each}
    </svg>

    {#if hover !== null}
      {@const p = points[hover]}
      <div class="tip" style:left="{tipLeft}px" class:flip={tipLeft > width - 140} aria-hidden="true">
        <div class="tip-day">{shortDay(p.day)}</div>
        {#each series as s, i (s.label)}
          <div class="tip-row">
            <span class="swatch {s.tone}"></span>
            <span class="grow">{s.label}</span>
            <span class="num">{(p.values[i] ?? 0).toLocaleString()}</span>
          </div>
        {/each}
      </div>
    {/if}
  {/if}
</div>

{#if series.length > 1}
  <div class="legend">
    {#each series as s (s.label)}
      <span class="legend-item"><span class="swatch {s.tone}"></span>{s.label}</span>
    {/each}
  </div>
{/if}

<style>
  .chart {
    position: relative;
    height: 180px;
    width: 100%;
  }
  svg {
    display: block;
    overflow: visible;
    touch-action: pan-y;
  }
  .grid {
    stroke: var(--hairline);
    stroke-width: 1;
  }
  .axis {
    fill: var(--text-3);
    font-size: 10.5px;
    font-family: var(--sans);
    font-variant-numeric: tabular-nums;
  }
  .band {
    fill: var(--surface-hover);
  }
  .bar {
    transition: opacity 0.12s;
  }
  .bar.accent {
    fill: var(--accent);
  }
  .bar.info {
    fill: var(--info);
  }
  .bar.ok {
    fill: var(--ok);
  }
  .bar.warn {
    fill: var(--warn);
  }
  .bar.danger {
    fill: var(--danger);
  }
  .bar.neutral {
    fill: var(--text-3);
  }
  .bar.dim {
    opacity: 0.45;
  }
  .tip {
    position: absolute;
    top: 0;
    transform: translateX(12px);
    min-width: 128px;
    padding: 7px 9px;
    border-radius: 6px;
    border: 1px solid var(--border-strong);
    background: var(--surface-3);
    box-shadow: var(--shadow);
    font-size: 11.5px;
    pointer-events: none;
    z-index: 2;
  }
  .tip.flip {
    transform: translateX(calc(-100% - 12px));
  }
  .tip-day {
    color: var(--text-3);
    margin-bottom: 4px;
  }
  .tip-row {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .swatch {
    width: 8px;
    height: 8px;
    border-radius: 2px;
    flex-shrink: 0;
  }
  .swatch.accent {
    background: var(--accent);
  }
  .swatch.info {
    background: var(--info);
  }
  .swatch.ok {
    background: var(--ok);
  }
  .swatch.warn {
    background: var(--warn);
  }
  .swatch.danger {
    background: var(--danger);
  }
  .swatch.neutral {
    background: var(--text-3);
  }
  .legend {
    display: flex;
    gap: 14px;
    padding-top: 8px;
    font-size: 11.5px;
    color: var(--text-2);
  }
  .legend-item {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  @media (prefers-reduced-motion: reduce) {
    .bar {
      transition: none;
    }
  }
</style>
