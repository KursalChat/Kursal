<script lang="ts">
  import { formatFileSize } from '#lib/utils/bytes.js';
  import { t } from '#lib/i18n/index.js';
  import {
    nodeStats,
    processStatsAvailable,
    sparkPoints,
    trackNodeStats,
    type SeriesKey,
  } from './nodeStats.svelte.js';

  trackNodeStats();

  const series = $derived(nodeStats.series);
  const full = $derived(processStatsAvailable());
</script>

{#if nodeStats.current}
  {const stats = $derived(nodeStats.current)}
  {#snippet sparkline(key: SeriesKey, ceilLabel: string)}
    {const s = $derived(series[key])}
    {const pts = $derived(sparkPoints(s.hist, s.ceil))}
    <svg class="spark" viewBox="0 0 100 24" preserveAspectRatio="none" aria-hidden="true">
      <line class="spark-base" x1="0" y1="22" x2="100" y2="22" />
      {#if pts}
        <polyline points={pts} />
      {/if}
    </svg>
    <span class="tile-scale">{t('home.tileScale', { max: ceilLabel })}</span>
  {/snippet}
  <section class={['tile-grid', { 'net-only': !full }]} aria-label={t('home.statusHeading')}>
    {#if full}
      <div class="tile">
        <span class="tile-label">{t('home.tileCpu')}</span>
        <span class="tile-value">{stats.cpuPercent.toFixed(1)}%</span>
        {@render sparkline('cpu', `${series.cpu.ceil}%`)}
      </div>
      <div class="tile">
        <span class="tile-label">{t('home.tileMem')}</span>
        <span class="tile-value">{formatFileSize(stats.memBytes)}</span>
        {@render sparkline('mem', formatFileSize(series.mem.ceil))}
      </div>
    {/if}
    <div class="tile">
      <span class="tile-label">{t('home.tileDown')}</span>
      <span class="tile-value">{formatFileSize(Math.round(stats.rateIn)) || '0 B'}/s</span>
      {@render sparkline('in', `${formatFileSize(series.in.ceil)}/s`)}
    </div>
    <div class="tile">
      <span class="tile-label">{t('home.tileUp')}</span>
      <span class="tile-value">{formatFileSize(Math.round(stats.rateOut)) || '0 B'}/s</span>
      {@render sparkline('out', `${formatFileSize(series.out.ceil)}/s`)}
    </div>
  </section>
{/if}

<style>
  .tile-grid {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 10px;
    animation: rise 0.4s cubic-bezier(0.22, 1, 0.36, 1) both;
  }
  @media (prefers-reduced-motion: reduce) {
    .tile-grid {
      animation: none;
    }
  }
  .tile-grid.net-only {
    grid-template-columns: repeat(2, 1fr);
  }
  .tile {
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: 10px 12px 8px;
    background: var(--bg-tertiary);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    min-width: 0;
  }
  .tile-label {
    font-size: 10px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.07em;
    color: var(--text-muted);
    white-space: nowrap;
  }
  .tile-value {
    font-size: 14.5px;
    font-weight: 600;
    color: var(--text-primary);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .spark {
    width: 100%;
    height: 24px;
    margin-top: 2px;
    overflow: visible;
  }
  .spark polyline {
    fill: none;
    stroke: var(--accent);
    stroke-width: 2;
    stroke-linejoin: round;
    stroke-linecap: round;
    vector-effect: non-scaling-stroke;
  }
  .spark-base {
    stroke: var(--border);
    stroke-width: 1;
    vector-effect: non-scaling-stroke;
  }
  .tile-scale {
    font-size: 9px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  @media (max-width: 480px) {
    .tile-grid {
      grid-template-columns: repeat(2, 1fr);
    }
  }
</style>
