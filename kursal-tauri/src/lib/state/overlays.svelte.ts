import { untrack } from 'svelte';
import { fromAction } from 'svelte/attachments';
import { page } from '$app/state';
import { parentOf, popTo } from './stack.svelte.js';

export interface LayerOptions {
  onClose: () => void;
  dismissible?: boolean;
  // Route sub-states (a settings detail pane) answer the back button but not Escape.
  escape?: boolean;
}

interface Layer {
  id: number;
  opts: LayerOptions;
}

let layers = $state.raw<Layer[]>([]);
let seq = 0;

export const overlays = {
  // Layers that take Escape: real overlays, not route sub-states.
  get open() {
    return layers.some((l) => l.opts.escape !== false);
  },
};

// Untracked: an effect that pushes a layer would otherwise re-run on every push.
export function pushLayer(opts: LayerOptions) {
  const layer: Layer = { id: ++seq, opts };
  layers = [...untrack(() => layers), layer];
  return {
    update(next: LayerOptions) {
      layer.opts = next;
    },
    pop() {
      layers = untrack(() => layers).filter((l) => l !== layer);
    },
  };
}

function closeTop(fromEscape: boolean): boolean {
  for (let i = layers.length - 1; i >= 0; i--) {
    const { opts } = layers[i];
    if (fromEscape && opts.escape === false) continue;
    if (opts.dismissible !== false) opts.onClose();
    return true;
  }
  return false;
}

export function layer(options: () => LayerOptions) {
  return fromAction((_node: HTMLElement, opts: LayerOptions) => {
    const handle = pushLayer(opts);
    return {
      update: handle.update,
      destroy: handle.pop,
    };
  }, options);
}

function isRoot(path: string): boolean {
  return path === '/' || path.startsWith('/onboarding');
}

export function navigateUp(): boolean {
  if (isRoot(page.url.pathname)) return false;
  void popTo(parentOf(page.url.pathname));
  return true;
}

// Returns false when nothing in the app wanted the press, so the caller can
// hand it to the OS.
export function handleBack(): boolean {
  return closeTop(false) || navigateUp();
}

// Bubble phase, registered first: a field that claims Escape for itself (by
// stopping or preventing it) still wins, and later window listeners never see it.
if (typeof window !== 'undefined') {
  window.addEventListener('keydown', (e) => {
    if (e.key !== 'Escape' || e.isComposing || e.defaultPrevented) return;
    if (!closeTop(true)) return;
    e.preventDefault();
    e.stopImmediatePropagation();
  });
}
