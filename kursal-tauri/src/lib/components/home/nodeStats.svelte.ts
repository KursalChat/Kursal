import { isMobile } from '#lib/api/window.js';
import { getNodeStats, startNodeStats, stopNodeStats } from '#lib/api/settings.js';
import type { NodeStats } from '#lib/api/settings.js';
import { appFocusState } from '#lib/state/appFocus.svelte.js';
import { onEvent } from '#lib/api/events.js';

const SPARK_LEN = 30;

export type SeriesKey = 'cpu' | 'mem' | 'in' | 'out';

// Module scope so sparkline history survives navigating away and back;
// component state would reset and leave the charts blank for two polls.
export const nodeStats = $state({
  current: null as NodeStats | null,
  series: {
    cpu: { hist: [], ceil: 0 },
    mem: { hist: [], ceil: 0 },
    in: { hist: [], ceil: 0 },
    out: { hist: [], ceil: 0 },
  } as Record<SeriesKey, { hist: number[]; ceil: number }>,
});

// Round up to 1/2/5 x 10^n so the y-domain only moves at meaningful thresholds.
function niceCeil(v: number): number {
  if (!(v > 0)) return 1;
  const mag = Math.pow(10, Math.floor(Math.log10(v)));
  const n = v / mag;
  return (n <= 1 ? 1 : n <= 2 ? 2 : n <= 5 ? 5 : 10) * mag;
}

function pushSample(key: SeriesKey, raw: number) {
  const s = nodeStats.series[key];
  const v = Number.isFinite(raw) ? Math.max(raw, 0) : 0;
  const hist = s.hist;
  hist.push(v);
  if (hist.length > SPARK_LEN) hist.splice(0, hist.length - SPARK_LEN);
  let max = 0;
  for (const n of hist) if (n > max) max = n;
  // Grow onto a new peak at once, but shrink only once the window falls to a
  // quarter of the domain, and then only to half-height. Rescaling to the window
  // max on every scroll-off drew a rising line for what was really a falling value.
  const target = niceCeil(max);
  if (target > s.ceil) s.ceil = target;
  else if (max <= s.ceil / 4) s.ceil = niceCeil(max * 2);
}

// Fixed 0..ceil domain: height is always proportional to the real value.
export function sparkPoints(data: number[], ceil: number): string {
  if (data.length === 0 || ceil <= 0) return '';
  // One sample draws flat so a tile is never blank while history fills.
  const pts = data.length === 1 ? [data[0], data[0]] : data;
  const w = 100;
  const h = 24;
  const pad = 2;
  return pts
    .map((v, i) => {
      const x = (i / (pts.length - 1)) * w;
      const y = h - pad - Math.min(Math.max(v / ceil, 0), 1) * (h - pad * 2);
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .join(' ');
}

function applyStats(s: NodeStats) {
  nodeStats.current = s;
  if (!isMobile && s.memBytes > 0) {
    pushSample('cpu', s.cpuPercent);
    pushSample('mem', s.memBytes);
  }
  pushSample('in', s.rateIn);
  pushSample('out', s.rateOut);
}

export function processStatsAvailable(): boolean {
  return !isMobile && !!nodeStats.current && nodeStats.current.memBytes > 0;
}

// Call from a component's init. The core keeps one stats timer, so only one
// mounted component may track at a time.
export function trackNodeStats() {
  $effect(() => {
    if (!appFocusState.focused) return;
    let cancelled = false;

    // One immediate sample so the tiles aren't blank until the first tick.
    void getNodeStats()
      .then((s) => !cancelled && applyStats(s))
      .catch(() => {
        if (!cancelled) nodeStats.current = null;
      });

    const unlisten = onEvent('node_stats', (payload) => {
      if (!cancelled) applyStats(payload);
    });
    void startNodeStats().catch(() => {});

    return () => {
      cancelled = true;
      unlisten();
      void stopNodeStats().catch(() => {});
    };
  });
}
