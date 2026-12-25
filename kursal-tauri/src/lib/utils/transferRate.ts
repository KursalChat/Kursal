const SMOOTHING_MS = 3000;
const MIN_SAMPLE_MS = 250;
const MIN_STALL_MS = 5000;
const SHOW_AFTER_MS = 3000;
const SHOW_IF_ETA_MS = 10_000;

export interface TransferRate {
  bytes: number;
  total: number;
  startedAt: number;
  lastAt: number;
  gapMs: number;
  sampleAt: number;
  sampleBytes: number;
  bytesPerMs: number;
  shown: boolean;
}

function stallLimit(r: TransferRate): number {
  return Math.max(MIN_STALL_MS, 4 * r.gapMs);
}

export function isStalled(r: TransferRate, now: number): boolean {
  return now - r.lastAt > stallLimit(r);
}

export function etaMs(r: TransferRate, now: number): number | null {
  if (r.bytesPerMs <= 0) return null;
  const sinceLast = Math.max(0, now - r.lastAt);
  return Math.max(0, (r.total - r.bytes) / r.bytesPerMs - sinceLast);
}

export function trackRate(
  prev: TransferRate | undefined,
  bytes: number,
  total: number,
  now: number
): TransferRate {
  if (!prev || bytes < prev.bytes) {
    return {
      bytes,
      total,
      startedAt: now,
      lastAt: now,
      gapMs: 0,
      sampleAt: now,
      sampleBytes: bytes,
      bytesPerMs: 0,
      shown: false,
    };
  }
  if (bytes === prev.bytes) return prev;

  const next: TransferRate = { ...prev, bytes, total, lastAt: now, gapMs: now - prev.lastAt };

  // After a stall the gap would drag the average down, so sampling restarts from here.
  if (isStalled(prev, now)) return { ...next, sampleAt: now, sampleBytes: bytes };

  const dt = now - prev.sampleAt;
  if (dt < MIN_SAMPLE_MS) return next;

  const sample = (bytes - prev.sampleBytes) / dt;
  const alpha = 1 - Math.exp(-dt / SMOOTHING_MS);
  next.bytesPerMs =
    prev.bytesPerMs > 0 ? prev.bytesPerMs + alpha * (sample - prev.bytesPerMs) : sample;
  next.sampleAt = now;
  next.sampleBytes = bytes;

  const eta = etaMs(next, now);
  next.shown =
    prev.shown || (now - next.startedAt >= SHOW_AFTER_MS && eta !== null && eta >= SHOW_IF_ETA_MS);
  return next;
}
