import { describe, it, expect } from 'vitest';
import { trackRate, etaMs, isStalled, type TransferRate } from './transferRate';

const MB = 1024 * 1024;

function feed(points: [number, number][], total: number): TransferRate {
  let r: TransferRate | undefined;
  for (const [at, bytes] of points) r = trackRate(r, bytes, total, at);
  return r!;
}

describe('trackRate', () => {
  it('measures a steady rate and shows the line for a long transfer', () => {
    const steps = Array.from({ length: 41 }, (_, i): [number, number] => [i * 250, i * 250 * 1000]);
    const r = feed(steps, 1000 * MB);
    expect(r.bytesPerMs).toBeCloseTo(1000, 0);
    expect(r.shown).toBe(true);
    expect(etaMs(r, r.lastAt)! / 1000).toBeCloseTo((1000 * MB - r.bytes) / 1000 / 1000, 0);
  });

  it('stays hidden when the transfer is about to finish', () => {
    const steps = Array.from({ length: 17 }, (_, i): [number, number] => [i * 250, i * 250 * MB]);
    expect(feed(steps, 4200 * MB).shown).toBe(false);
  });

  it('flags a stall and restarts on a lower byte count', () => {
    const r = feed(
      [
        [0, 0],
        [500, MB],
      ],
      100 * MB
    );
    expect(isStalled(r, 2000)).toBe(false);
    expect(isStalled(r, 10_000)).toBe(true);
    expect(trackRate(r, 0, 100 * MB, 10_000).startedAt).toBe(10_000);
  });
});
