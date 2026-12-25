import { quintOut, backOut } from 'svelte/easing';

// JS mirrors of the --dur-* and --ease-* tokens in app.css.
export const DUR = { fast: 140, base: 220, slow: 340 } as const;
export const easeOut = quintOut;
export const easeSpring = backOut;

export const SPRING = { stiffness: 0.16, damping: 0.68 } as const;

// Where a flick would coast to under iOS-like deceleration. `velocity` is px/ms.
export function project(velocity: number, deceleration = 0.998): number {
  return (velocity * deceleration) / (1 - deceleration);
}

// Faster flicks settle sooner, so the release never looks slower than the hand.
export function settleMs(remaining: number, velocity: number): number {
  const speed = Math.abs(velocity);
  if (speed < 0.05) return DUR.base;
  return Math.round(Math.min(DUR.slow, Math.max(DUR.fast, Math.abs(remaining) / speed)));
}
