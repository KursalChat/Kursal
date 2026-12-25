<script lang="ts">
  import type { Snippet } from 'svelte';
  import { fromAction } from 'svelte/attachments';
  import type { MenuAction } from '#lib/utils/menu.js';
  import ActionList from './ActionList.svelte';
  import Sheet from './Sheet.svelte';
  import { portal } from '#lib/utils/portal.js';
  import { dismissable } from '#lib/utils/dismiss.js';
  import { trapFocus } from '#lib/utils/focusTrap.js';
  import { isTyping } from '#lib/utils/isTyping.js';
  import { pressGuard } from '#lib/utils/gestures.js';
  import { clamp, readInsetBounds } from '#lib/utils/geometry.js';
  import { viewport } from '#lib/state/viewport.svelte.js';

  let {
    actions,
    title,
    x = 0,
    y = 0,
    flipY,
    align = 'start',
    anchor,
    mode = 'auto',
    onClose,
    header,
  }: {
    actions: MenuAction[];
    title: string;
    x?: number;
    y?: number;
    // Top edge of the trigger: the menu opens above it when there's no room below `y`.
    flipY?: number;
    align?: 'start' | 'end';
    anchor?: HTMLElement | null;
    mode?: 'auto' | 'menu' | 'sheet';
    onClose: () => void;
    header?: Snippet;
  } = $props();

  const asSheet = $derived(
    mode === 'sheet' || (mode === 'auto' && (viewport.touch || viewport.compact))
  );

  let up = $state(false);

  function place(node: HTMLElement) {
    const r = node.getBoundingClientRect();
    const b = readInsetBounds(8);
    const start = align === 'end' ? x - r.width : x;
    const left = clamp(start, b.left, Math.max(b.left, b.right - r.width));
    up = y + 6 + r.height > b.bottom;
    const top = up ? Math.max(b.top, (flipY ?? y) - 6 - r.height) : y + 6;
    node.style.left = `${Math.round(left)}px`;
    node.style.top = `${Math.round(top)}px`;
  }

  let menuEl = $state<HTMLElement | null>(null);
  let opener: HTMLElement | null = null;

  // Opened by mouse, the list itself takes the keys, so no row shows a focus ring.
  function takeFocus(node: HTMLElement) {
    opener = document.activeElement as HTMLElement | null;
    const byKeyboard = !isTyping(opener) && !!opener?.matches(':focus-visible');
    node.querySelector<HTMLElement>(byKeyboard ? '[role="menuitem"]' : '[role="menu"]')?.focus();
  }

  // Focus goes back first: a message drops the button that opened this menu
  // as soon as both the menu and the focus are gone.
  function close() {
    if (menuEl?.contains(document.activeElement)) opener?.focus({ preventScroll: true });
    onClose();
  }
</script>

{#if asSheet}
  <Sheet
    mode="sheet"
    {title}
    {onClose}
    padding="22px max(10px, var(--safe-right)) 8px max(10px, var(--safe-left))"
    gap="0"
    z={300}
  >
    <div class="sheet-body" {@attach pressGuard}>
      {@render header?.()}
      <ActionList {actions} size="sheet" onRun={onClose} />
    </div>
  </Sheet>
{:else}
  <div
    class={['menu', { up, end: align === 'end' }]}
    aria-label={title}
    role="presentation"
    bind:this={menuEl}
    {@attach portal}
    {@attach fromAction(place)}
    {@attach dismissable(() => ({ onDismiss: close, anchors: [anchor], reflow: true }))}
    {@attach trapFocus({ returnFocus: false })}
    {@attach takeFocus}
    oncontextmenu={(e) => e.preventDefault()}
  >
    <ActionList {actions} onRun={close} />
  </div>
{/if}

<style>
  .sheet-body {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .menu {
    position: fixed;
    z-index: 2050;
    min-width: 184px;
    padding: 4px;
    background: var(--surface);
    backdrop-filter: var(--blur-md);
    -webkit-backdrop-filter: var(--blur-md);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-3);
    transform-origin: top left;
    animation: menu-in var(--dur-fast) var(--ease-out);
  }
  .menu.end {
    transform-origin: top right;
  }
  .menu.up {
    transform-origin: bottom left;
  }
  .menu.up.end {
    transform-origin: bottom right;
  }
  @keyframes menu-in {
    from {
      opacity: 0;
      transform: scale(0.94);
    }
  }
</style>
