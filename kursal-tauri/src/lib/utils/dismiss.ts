import { fromAction } from 'svelte/attachments';
import { pushLayer } from '#lib/state/overlays.svelte.js';

interface DismissOptions {
  onDismiss: () => void;
  anchors?: (HTMLElement | null | undefined)[];
  reflow?: boolean;
}

const USER_SCROLL_MS = 300;
const SCROLL_KEYS = new Set(['ArrowUp', 'ArrowDown', 'PageUp', 'PageDown', 'Home', 'End', ' ']);

// Closes a popover on an outside press, Escape or back. `anchors` are elements
// whose clicks must not count as outside, like the trigger. `reflow` also closes when
// the user scrolls or resizes, for popovers positioned against a rect that would drift.
export function dismissable(options: () => DismissOptions) {
  return fromAction(dismissAction, options);
}

function dismissAction(node: HTMLElement, options: DismissOptions) {
  let current = options;
  let scrollInputAt = -Infinity;

  function isInside(target: Node): boolean {
    if (node.contains(target)) return true;
    return (current.anchors ?? []).some((el) => el?.contains(target));
  }

  function onPointer(e: PointerEvent) {
    if (isInside(e.target as Node)) return;
    current.onDismiss();
  }

  function onScrollInput(e: Event) {
    if (!node.contains(e.target as Node)) scrollInputAt = performance.now();
  }

  function onScrollKey(e: KeyboardEvent) {
    if (!e.defaultPrevented && SCROLL_KEYS.has(e.key)) onScrollInput(e);
  }

  // The chat scrolls by itself when a message arrives, so a scroll only counts right
  // after user input. Grabbing a scrollbar is already an outside press.
  function onScroll() {
    if (performance.now() - scrollInputAt < USER_SCROLL_MS) current.onDismiss();
  }

  function onResize() {
    current.onDismiss();
  }

  const layer = pushLayer({ onClose: () => current.onDismiss() });
  window.addEventListener('pointerdown', onPointer, true);
  if (current.reflow) {
    window.addEventListener('wheel', onScrollInput, { capture: true, passive: true });
    window.addEventListener('touchmove', onScrollInput, { capture: true, passive: true });
    window.addEventListener('keydown', onScrollKey);
    window.addEventListener('scroll', onScroll, true);
    window.addEventListener('resize', onResize);
  }

  return {
    update(next: DismissOptions) {
      current = next;
    },
    destroy() {
      layer.pop();
      window.removeEventListener('pointerdown', onPointer, true);
      window.removeEventListener('wheel', onScrollInput, true);
      window.removeEventListener('touchmove', onScrollInput, true);
      window.removeEventListener('keydown', onScrollKey);
      window.removeEventListener('scroll', onScroll, true);
      window.removeEventListener('resize', onResize);
    },
  };
}
