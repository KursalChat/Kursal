<script lang="ts">
  import type { MenuAction } from '#lib/utils/menu.js';

  let {
    actions,
    size = 'menu',
    onRun,
  }: {
    actions: MenuAction[];
    size?: 'menu' | 'sheet' | 'popover';
    onRun?: (action: MenuAction) => void;
  } = $props();

  function run(action: MenuAction, shift: boolean) {
    action.run({ shift });
    onRun?.(action);
  }

  // Menu rows act on mouse press, so press-drag-release picks an item in one motion.
  function onPointerDown(e: PointerEvent, action: MenuAction) {
    if (size !== 'menu' || e.pointerType !== 'mouse' || e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    run(action, e.shiftKey);
  }

  function onKeydown(e: KeyboardEvent & { currentTarget: HTMLElement }) {
    if (e.altKey || e.ctrlKey || e.metaKey) return;
    const rows = [...e.currentTarget.querySelectorAll<HTMLElement>('.row')];
    const at = rows.indexOf(document.activeElement as HTMLElement);
    let next: number;
    if (e.key === 'ArrowDown') next = (at + 1) % rows.length;
    else if (e.key === 'ArrowUp') next = at > 0 ? at - 1 : rows.length - 1;
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = rows.length - 1;
    else return;
    e.preventDefault();
    rows[next]?.focus();
  }
</script>

<div class={['list', size]} role="menu" tabindex="-1" onkeydown={onKeydown}>
  {#each actions as action (action.id)}
    <button
      type="button"
      class={['row', { danger: action.danger }]}
      role="menuitem"
      onpointerdown={(e) => onPointerDown(e, action)}
      onclick={(e) => {
        e.stopPropagation();
        run(action, e.shiftKey);
      }}
    >
      <action.icon size={size === 'menu' ? 14 : 18} />
      <span>{action.label}</span>
    </button>
  {/each}
</div>

<style>
  .list {
    display: flex;
    flex-direction: column;
    gap: 1px;
    outline: none;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    padding: 8px 10px;
    border-radius: var(--radius-sm);
    font-size: var(--text-sm);
    color: var(--text-primary);
    text-align: left;
    white-space: nowrap;
    transition:
      background var(--transition),
      color var(--transition);
  }
  .row.danger {
    color: var(--danger);
  }
  .row:focus-visible {
    outline-offset: -2px;
  }
  /* WebKit skips :focus-visible when a script moves the focus after a click. */
  .menu .row:focus {
    background: var(--bg-hover);
  }
  .menu .row.danger:focus {
    background: var(--danger-dim);
  }
  @media (hover: hover) {
    .row:hover {
      background: var(--bg-hover);
    }
    .row.danger:hover {
      background: var(--danger-dim);
    }
  }

  .list.sheet {
    gap: 2px;
  }
  .sheet .row {
    gap: 14px;
    padding: 14px 16px;
    border-radius: var(--radius-md);
    font-size: var(--text-md);
  }
  .sheet .row:active,
  .popover .row:active {
    background: var(--bg-hover);
  }
  .popover .row {
    gap: 12px;
    padding: 11px 14px;
    border-radius: var(--radius-md);
    font-size: var(--text-md);
  }
</style>
