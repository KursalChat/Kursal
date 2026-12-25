<script lang="ts">
  import { onMount, untrack, type Snippet } from 'svelte';
  import ActionList from '#lib/components/ActionList.svelte';
  import { pushLayer } from '#lib/state/overlays.svelte.js';
  import { viewport } from '#lib/state/viewport.svelte.js';
  import { pressGuard } from '#lib/utils/gestures.js';
  import { portal } from '#lib/utils/portal.js';
  import { readInsetBounds } from '#lib/utils/geometry.js';
  import type { MenuAction } from '#lib/utils/menu.js';

  let {
    target,
    end,
    title,
    actions,
    onClose,
    reactions,
  }: {
    target: HTMLElement;
    end: boolean;
    title: string;
    actions: MenuAction[];
    onClose: () => void;
    reactions?: Snippet<[() => void]>;
  } = $props();

  const GAP = 8;
  const MIN_PREVIEW = 72;
  const CLOSE_MS = 200;

  // Read once: the clone stays where the message was when it was pressed.
  const origin = untrack(() => target.getBoundingClientRect());
  const edge = untrack(() => (target.querySelector('.bubble') ?? target).getBoundingClientRect());

  let previewEl = $state<HTMLElement | null>(null);
  let barEl = $state<HTMLElement | null>(null);
  let menuEl = $state<HTMLElement | null>(null);
  let bounds = $state(readInsetBounds(GAP));
  let barH = $state(0);
  let menuH = $state(0);
  let entered = $state(false);
  let closing = $state(false);

  const open = $derived(entered && !closing);

  const place = $derived.by(() => {
    const b = bounds;
    const room = b.bottom - b.top - barH - menuH - GAP * 2;
    const height = Math.min(origin.height, Math.max(room, MIN_PREVIEW));
    const top = Math.max(b.top + barH + GAP, Math.min(origin.top, b.bottom - menuH - GAP - height));
    return {
      top,
      height,
      clipped: height < origin.height,
      barTop: top - GAP - barH,
      menuTop: top + height + GAP,
      menuMax: Math.max(b.bottom - (top + height + GAP), MIN_PREVIEW),
    };
  });

  const side = $derived(
    end
      ? `right:${Math.max(window.innerWidth - edge.right, window.innerWidth - bounds.right)}px`
      : `left:${Math.max(edge.left, bounds.left)}px`
  );

  function measure() {
    barH = barEl?.offsetHeight ?? 0;
    menuH = menuEl?.scrollHeight ?? 0;
  }

  function dismiss() {
    if (closing) return;
    closing = true;
    setTimeout(onClose, viewport.reducedMotion ? 0 : CLOSE_MS);
  }

  onMount(() => {
    const clone = target.cloneNode(true) as HTMLElement;
    clone.setAttribute('inert', '');
    clone.style.width = `${origin.width}px`;
    previewEl?.appendChild(clone);
    // The clone stands in for the row until the layer is gone.
    target.style.visibility = 'hidden';

    measure();
    const raf = requestAnimationFrame(() => (entered = true));
    const onResize = () => {
      bounds = readInsetBounds(GAP);
      measure();
    };
    window.addEventListener('resize', onResize);
    const layer = pushLayer({ onClose: dismiss });

    return () => {
      cancelAnimationFrame(raf);
      window.removeEventListener('resize', onResize);
      layer.pop();
      target.style.visibility = '';
    };
  });
</script>

<div
  class={['focus', { open, end }]}
  role="dialog"
  aria-label={title}
  {@attach portal}
  {@attach pressGuard}
>
  <button class="scrim" tabindex="-1" aria-hidden="true" onclick={dismiss}></button>

  <div
    class={['preview', { clipped: place.clipped }]}
    bind:this={previewEl}
    aria-hidden="true"
    style:left="{origin.left}px"
    style:top="{origin.top}px"
    style:height={place.clipped ? `${place.height}px` : null}
    style:translate={open ? `0 ${place.top - origin.top}px` : null}
  ></div>

  {#if reactions}
    <div class="bar" bind:this={barEl} style="top:{place.barTop}px;{side}">
      {@render reactions(dismiss)}
    </div>
  {/if}

  <div
    class="menu"
    bind:this={menuEl}
    style="top:{place.menuTop}px;max-height:{place.menuMax}px;{side}"
  >
    <ActionList {actions} size="popover" onRun={dismiss} />
  </div>
</div>

<style>
  .focus {
    position: fixed;
    inset: 0;
    z-index: 300;
  }
  .scrim {
    position: absolute;
    inset: 0;
    width: 100%;
    background: var(--scrim);
    backdrop-filter: var(--blur-md);
    -webkit-backdrop-filter: var(--blur-md);
    opacity: 0;
    touch-action: none;
    transition: opacity var(--dur-base) var(--ease-out);
  }
  .open .scrim {
    opacity: 1;
  }

  .preview {
    position: fixed;
    pointer-events: none;
    transition:
      translate 320ms var(--ease-spring),
      scale 320ms var(--ease-spring);
  }
  .open .preview {
    scale: 1.02;
  }
  .preview.clipped {
    overflow: hidden;
    -webkit-mask-image: linear-gradient(to bottom, #000 80%, transparent);
    mask-image: linear-gradient(to bottom, #000 80%, transparent);
  }

  .bar,
  .menu {
    position: fixed;
    max-width: calc(100vw - 16px);
    opacity: 0;
    scale: 0.85;
    transition:
      opacity var(--dur-fast) var(--ease-out),
      scale 280ms var(--ease-spring);
  }
  .bar {
    transform-origin: bottom left;
  }
  .menu {
    transform-origin: top left;
    min-width: 210px;
    padding: 4px;
    overflow-y: auto;
    overscroll-behavior: contain;
    border-radius: var(--radius-lg);
    background: var(--bg-secondary);
    border: 1px solid var(--border-light);
    box-shadow: var(--shadow-3);
  }
  .end .bar {
    transform-origin: bottom right;
  }
  .end .menu {
    transform-origin: top right;
  }
  .open .bar,
  .open .menu {
    opacity: 1;
    scale: 1;
  }

  @media (prefers-reduced-motion: reduce) {
    .scrim,
    .preview,
    .bar,
    .menu {
      transition: none;
    }
  }
</style>
