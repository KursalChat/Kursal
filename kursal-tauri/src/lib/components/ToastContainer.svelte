<script lang="ts">
  import { fly } from 'svelte/transition';
  import { notifications } from '#lib/state/notifications.svelte.js';
  import { viewport } from '#lib/state/viewport.svelte.js';
  import { swipe } from '#lib/utils/gestures.js';
  import { project } from '#lib/utils/motion.js';
  import { t } from '#lib/i18n/index.js';
  import Badge from '#lib/components/Badge.svelte';

  const DISMISS_AT = 80;
  const PILL_DISMISS_AT = 24;

  const pill = $derived(viewport.compact);

  let drag = $state<Record<string, number>>({});
  let following = $state<string | null>(null);

  function release(id: string, d: number, v: number) {
    following = null;
    const flung = d + project(v) * 0.15;
    if (pill ? flung <= -PILL_DISMISS_AT : Math.abs(flung) >= DISMISS_AT) {
      notifications.dismiss(id);
      return;
    }
    delete drag[id];
  }
</script>

<div class={['container', { pill }]}>
  {#each notifications.toasts as toast, index (toast.id)}
    {const d = $derived(drag[toast.id] ?? 0)}
    <div
      in:fly={pill ? { y: -16, duration: 220 } : { y: 10, duration: 200 }}
      out:fly={
        pill ? { y: -40, duration: 150 } : { x: Math.sign(d) * 120, y: d ? 0 : 10, duration: 150 }
      }
      onoutroend={() => delete drag[toast.id]}
      class={['toast', toast.kind, { following: following === toast.id }]}
      role={toast.kind === 'error' ? 'alert' : 'status'}
      style={`--stack-index: ${index}; --stack-count: ${notifications.toasts.length};`}
      style:translate={d ? (pill ? `0 ${d}px` : `${d}px 0`) : undefined}
      style:opacity={d ? Math.max(0.2, 1 - Math.abs(d) / (pill ? 80 : 240)) : undefined}
      {@attach swipe(() => ({
        axis: pill ? 'y' : 'x',
        direction: pill ? -1 : undefined,
        onMove: (m) => {
          following = toast.id;
          drag[toast.id] = pill ? Math.min(0, m.dy) : m.dx;
        },
        onEnd: (r) => release(toast.id, pill ? r.dy : r.dx, pill ? r.vy : r.vx),
      }))}
    >
      <span class="toast-msg">{toast.message}</span>
      {#if toast.count > 1}
        {#key toast.count}
          <span class="toast-count"><Badge count={toast.count} size="sm" /></span>
        {/key}
      {/if}
      {#if toast.action}
        {const action = $derived(toast.action)}
        <button
          class="toast-action"
          onclick={() => {
            action.onClick();
            notifications.dismiss(toast.id);
          }}
        >
          {action.label}
        </button>
      {/if}
      <button
        class="toast-dismiss"
        onclick={() => notifications.dismiss(toast.id)}
        aria-label={t('common.close')}
      >
        ×
      </button>
    </div>
  {/each}
</div>

<style>
  .container {
    position: fixed;
    bottom: calc(24px + var(--safe-bottom));
    right: calc(24px + var(--safe-right));
    display: flex;
    flex-direction: column;
    gap: 8px;
    z-index: 10000;
    pointer-events: none;
  }

  .toast {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 12px 16px;
    background: var(--bg-secondary);
    border-radius: var(--radius-md);
    border-left: 3px solid var(--kind);
    font-size: 14px;
    pointer-events: all;
    min-width: 240px;
    position: relative;
    touch-action: none;
    transition:
      transform var(--transition),
      translate var(--dur-base) var(--ease-spring),
      margin var(--transition),
      opacity var(--transition),
      box-shadow var(--transition);
    box-shadow: 0 8px 18px rgba(2, 6, 23, 0.24);
  }
  .toast.following {
    transition: none;
  }

  @media (hover: hover) {
    .container:not(.pill):not(:hover) .toast {
      --depth: calc(var(--stack-count) - var(--stack-index) - 1);
      transform: translateY(calc(var(--depth) * 6px)) scale(calc(1 - var(--depth) * 0.02));
      opacity: calc(1 - var(--depth) * 0.12);
    }
  }

  @media (hover: hover) {
    .container:not(.pill):not(:hover) .toast + .toast {
      margin-top: -38px;
    }
  }

  @media (hover: hover) {
    .container:not(.pill):not(:hover) .toast:not(:last-child) {
      pointer-events: none;
    }
  }

  @media (hover: hover) {
    .container:hover .toast {
      transform: none;
      opacity: 1;
    }
  }

  .toast.success {
    --kind: var(--success);
  }
  .toast.error {
    --kind: var(--danger);
  }
  .toast.info {
    --kind: var(--accent);
  }
  .toast.warning {
    --kind: var(--warning);
  }

  .toast-msg {
    flex: 1;
    min-width: 0;
  }
  .toast-count {
    display: inline-flex;
    flex-shrink: 0;
  }
  @media (prefers-reduced-motion: no-preference) {
    .toast-count {
      animation: count-pop var(--dur-base) var(--ease-spring);
    }
  }
  @keyframes count-pop {
    from {
      scale: 1.35;
    }
  }
  .toast-action {
    flex-shrink: 0;
    font-size: 12.5px;
    font-weight: 700;
    color: var(--accent);
    padding: 2px 4px;
    text-transform: uppercase;
    letter-spacing: 0.03em;
  }
  @media (hover: hover) {
    .toast-action:hover {
      color: var(--accent-hover);
    }
  }
  .toast-dismiss {
    flex-shrink: 0;
    opacity: 0.5;
    font-size: 18px;
    line-height: 1;
    padding: 0;
  }
  @media (hover: hover) {
    .toast-dismiss:hover {
      opacity: 1;
    }
  }

  /* Compact: one pill at the top, clear of the composer. Toasts share one grid
     cell so a replacement crossfades in place instead of stacking. */
  .container.pill {
    top: calc(var(--safe-top) + 8px);
    bottom: auto;
    left: max(12px, var(--safe-left));
    right: max(12px, var(--safe-right));
    display: grid;
    justify-items: center;
  }
  .pill .toast {
    grid-area: 1 / 1;
    min-width: 0;
    max-width: 100%;
    gap: 8px;
    padding: 8px 14px 8px 12px;
    border: 1px solid var(--border-light);
    border-radius: 18px;
    background: var(--surface);
    backdrop-filter: blur(12px);
    -webkit-backdrop-filter: blur(12px);
    box-shadow: 0 6px 20px rgba(2, 6, 23, 0.22);
    font-size: 13px;
    line-height: 1.35;
  }
  .pill .toast::before {
    content: '';
    flex-shrink: 0;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--kind);
  }
  .pill .toast-msg {
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .pill .toast-action {
    margin: -4px -6px -4px 0;
    padding: 4px 6px;
  }
  .pill .toast-dismiss {
    display: none;
  }
</style>
