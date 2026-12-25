<script lang="ts">
  import type { Snippet } from 'svelte';
  import { fade, scale } from 'svelte/transition';
  import { trapFocus } from '#lib/utils/focusTrap.js';
  import { dragBackdrop } from '#lib/utils/dragBackdrop.js';
  import { portal } from '#lib/utils/portal.js';
  import { swipe, type SwipeRelease } from '#lib/utils/gestures.js';
  import { layer } from '#lib/state/overlays.svelte.js';
  import { viewport } from '#lib/state/viewport.svelte.js';
  import { DUR, easeOut, project, settleMs } from '#lib/utils/motion.js';

  let {
    title,
    labelledBy,
    onClose,
    dismissible = true,
    mode = 'auto',
    width = 380,
    height,
    maxHeight,
    padding = '22px',
    gap = '14px',
    scroll = false,
    z = 1000,
    children,
  }: {
    title?: string;
    labelledBy?: string;
    onClose: () => void;
    dismissible?: boolean;
    mode?: 'auto' | 'dialog' | 'sheet';
    width?: number;
    height?: string;
    maxHeight?: string;
    padding?: string;
    gap?: string;
    scroll?: boolean;
    z?: number;
    children: Snippet;
  } = $props();

  // Only the top strip drags, so text selection and taps in the body never move or dismiss the sheet.
  const GRAB_ZONE = 56;

  const asSheet = $derived(mode === 'sheet' || (mode === 'auto' && viewport.compact));

  let panelEl = $state<HTMLElement | null>(null);
  let dragY = $state(0);
  let dragging = $state(false);
  let leaveVelocity = 0;

  const dragProgress = $derived(
    panelEl && dragY > 0 ? Math.min(1, dragY / panelEl.offsetHeight) : 0
  );

  function scrolledWithin(target: EventTarget | null): boolean {
    let el = target instanceof Element ? target : null;
    while (el && panelEl?.contains(el)) {
      if (el.scrollTop > 0) return true;
      if (el === panelEl) break;
      el = el.parentElement;
    }
    return false;
  }

  function inGrabZone(e: TouchEvent): boolean {
    if (!panelEl) return false;
    return e.touches[0].clientY - panelEl.getBoundingClientRect().top < GRAB_ZONE;
  }

  function onDragMove({ dy }: { dy: number }) {
    dragging = true;
    const resist = dismissible ? 1 : 3;
    dragY = dy > 0 ? dy / resist : dy / 6;
  }

  function onDragEnd({ dy, vy }: SwipeRelease) {
    dragging = false;
    const h = panelEl?.offsetHeight ?? 1;
    if (dismissible && dy > 0 && (dy + project(vy) > h * 0.45 || vy > 0.6)) {
      leaveVelocity = vy;
      onClose();
      return;
    }
    dragY = 0;
  }

  function panelIn(node: Element) {
    if (!asSheet) return scale(node, { duration: DUR.base, start: 0.94, opacity: 0 });
    return {
      duration: DUR.slow,
      easing: easeOut,
      css: (_t: number, u: number) => `transform: translateY(${u * 100}%)`,
    };
  }

  function panelOut(node: Element) {
    if (!asSheet) return scale(node, { duration: 160, start: 0.94, opacity: 0 });
    const from = dragY;
    const remaining = (panelEl?.offsetHeight ?? 400) - from;
    return {
      duration: leaveVelocity > 0 ? settleMs(remaining, leaveVelocity) : DUR.base,
      easing: easeOut,
      css: (_t: number, u: number) =>
        `transform: translateY(calc(${from * (1 - u)}px + ${u * 100}%))`,
    };
  }
</script>

<div
  class={['layer', { sheet: asSheet }]}
  style:z-index={z}
  {@attach portal}
  {@attach layer(() => ({ onClose, dismissible }))}
>
  <div
    class="backdrop"
    role="presentation"
    style:opacity={dragProgress ? 1 - dragProgress : null}
    in:fade={{ duration: 200 }}
    out:fade={{ duration: 150 }}
    {@attach dragBackdrop(() => dismissible && onClose())}
  ></div>
  <div
    bind:this={panelEl}
    class={['panel', { scroll, dragging }]}
    style="--modal-width: {width}px; --modal-padding: {padding}; --modal-gap: {gap};{height
      ? ` --modal-height: ${height};`
      : ''}{maxHeight ? ` --modal-max-height: ${maxHeight};` : ''}"
    style:transform={dragY ? `translateY(${dragY}px)` : null}
    in:panelIn
    out:panelOut
    role="dialog"
    aria-modal="true"
    aria-label={labelledBy ? undefined : title}
    aria-labelledby={labelledBy}
    tabindex="-1"
    {@attach trapFocus()}
    {@attach swipe(() => ({
      axis: 'y',
      direction: 1,
      enabled: asSheet,
      canStart: (e) => inGrabZone(e) && !scrolledWithin(e.target),
      onMove: onDragMove,
      onEnd: onDragEnd,
    }))}
  >
    {#if asSheet}
      <div class="grip" aria-hidden="true"></div>
    {/if}
    {@render children()}
  </div>
</div>

<style>
  .layer {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: max(16px, var(--safe-top)) max(16px, var(--safe-right)) max(16px, var(--safe-bottom))
      max(16px, var(--safe-left));
  }

  .backdrop {
    position: absolute;
    inset: 0;
    background: var(--scrim);
  }

  .panel {
    position: relative;
    background: var(--bg-secondary);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    padding: var(--modal-padding);
    width: 100%;
    max-width: var(--modal-width);
    height: var(--modal-height, auto);
    max-height: var(--modal-max-height, 100%);
    display: flex;
    flex-direction: column;
    gap: var(--modal-gap);
    box-shadow: var(--shadow-3);
    overflow: hidden;
    transition: transform var(--dur-base) var(--ease-spring);
  }
  .panel.dragging {
    transition: none;
  }
  .panel.scroll {
    max-height: var(--modal-max-height, min(80vh, 100%));
    overflow-y: auto;
    overscroll-behavior: contain;
  }

  .layer.sheet {
    align-items: flex-end;
    padding: calc(var(--safe-top) + 24px) 0 0;
  }
  .sheet .panel {
    max-width: 640px;
    max-height: 100%;
    border-radius: var(--radius-lg) var(--radius-lg) 0 0;
    /* A transparent border keeps the panel colour under the gesture bar or keyboard. */
    border-bottom: max(var(--safe-bottom), var(--kb-overlap, 0px)) solid transparent;
    box-shadow: 0 -8px 32px rgba(0, 0, 0, 0.35);
  }
  .sheet .panel.scroll {
    max-height: 100%;
  }

  .grip {
    position: absolute;
    top: 6px;
    left: 50%;
    translate: -50% 0;
    width: 36px;
    height: 4px;
    border-radius: 999px;
    background: var(--border);
    pointer-events: none;
  }
</style>
