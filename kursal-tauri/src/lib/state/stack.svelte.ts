import { goto } from '$app/navigation';
import { viewport } from './viewport.svelte.js';
import { DUR } from '#lib/utils/motion.js';

// Compact layout only: the page layer that slides over the conversation list.
export const stack = $state({
  // 0..1 of the page dragged away by an edge swipe, null when nothing is dragging.
  drag: null as number | null,
  leaving: false,
});

export function parentOf(path: string): string {
  const parts = path.split('/').filter(Boolean);
  if (parts[0] === 'chat') return '/';
  return '/' + parts.slice(0, -1).join('/');
}

// The page slides off before the route changes, so what moves is the page
// being left and not the list's empty route.
export async function popTo(path: string) {
  if (stack.leaving) return;
  const slide = path === '/' && viewport.compact && !viewport.reducedMotion;
  if (slide) {
    stack.leaving = true;
    await new Promise((resolve) => setTimeout(resolve, DUR.slow));
  }
  try {
    await goto(path, { replace: true });
  } finally {
    stack.leaving = false;
  }
}
