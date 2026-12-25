import { MediaQuery } from 'svelte/reactivity';

// Keep in sync with the two CSS breakpoints: 768px (compact) and 480px (narrow).
const compact = new MediaQuery('max-width: 768px', false);
const narrow = new MediaQuery('max-width: 480px', false);
const touch = new MediaQuery('pointer: coarse', false);
const reducedMotion = new MediaQuery('prefers-reduced-motion: reduce', false);

export const viewport = {
  get compact() {
    return compact.current;
  },
  get narrow() {
    return narrow.current;
  },
  get touch() {
    return touch.current;
  },
  get reducedMotion() {
    return reducedMotion.current;
  },
};
