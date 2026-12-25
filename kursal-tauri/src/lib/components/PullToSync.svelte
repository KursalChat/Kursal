<script lang="ts">
  import type { Snippet } from 'svelte';
  import { RefreshCw } from '@lucide/svelte';
  import { swipe } from '#lib/utils/gestures.js';
  import * as haptics from '#lib/utils/haptics.js';
  import { log } from '#lib/utils/log.js';
  import { offlineSyncState } from '#lib/state/offlineSync.svelte.js';
  import { syncOfflineNow } from '#lib/api/messages.js';

  let { enabled, children }: { enabled: boolean; children: Snippet } = $props();

  const TRIGGER = 56;
  const MAX_PULL = 120;
  const HOLD = 44;
  const START_WAIT_MS = 1500;
  const MAX_HOLD_MS = 4000;

  let node = $state<HTMLElement>();
  let pull = $state(0);
  let following = $state(false);
  let syncing = $state(false);
  let started = false;
  let timers: ReturnType<typeof setTimeout>[] = [];

  const armed = $derived(pull >= TRIGGER);
  const offset = $derived(syncing ? HOLD : pull);

  function resist(dy: number): number {
    return dy <= 0 ? 0 : MAX_PULL * (1 - Math.exp(-dy / MAX_PULL));
  }

  function onMove({ dy }: { dy: number }) {
    following = true;
    const next = resist(dy);
    if (next >= TRIGGER !== pull >= TRIGGER) void haptics.select();
    pull = next;
  }

  function onEnd() {
    following = false;
    if (armed && !syncing) begin();
    pull = 0;
  }

  function finish() {
    timers.forEach(clearTimeout);
    timers = [];
    syncing = false;
  }

  // The core sweep can run for a while. The spinner covers its start, and the
  // sidebar's sync indicator carries the rest.
  function begin() {
    syncing = true;
    started = false;
    void haptics.impact('light');
    void syncOfflineNow().catch((e) => log.error('sync_offline_now failed', e));
    timers = [
      setTimeout(() => !started && finish(), START_WAIT_MS),
      setTimeout(finish, MAX_HOLD_MS),
    ];
  }

  $effect(() => {
    if (!syncing) return;
    if (offlineSyncState.active) started = true;
    else if (started) finish();
  });

  $effect(() => () => timers.forEach(clearTimeout));
</script>

<!-- Must be the direct child of a flex-column scroll container, which it fills. -->
<div
  class={['pull', { following }]}
  bind:this={node}
  style:translate={offset ? `0 ${offset}px` : undefined}
  {@attach swipe(() => ({
    axis: 'y',
    direction: 1,
    enabled: enabled && !syncing,
    canStart: () => (node?.parentElement?.scrollTop ?? 1) <= 0,
    onMove,
    onEnd,
  }))}
>
  {#if enabled}
    <div
      class={['indicator', { armed, syncing }]}
      style:opacity={syncing ? 1 : Math.min(1, pull / TRIGGER)}
      aria-hidden="true"
    >
      <span class="icon" style:rotate={syncing ? undefined : `${pull * 3}deg`}>
        <RefreshCw size={18} />
      </span>
    </div>
  {/if}
  {@render children()}
</div>

<style>
  .pull {
    position: relative;
    flex: 1 0 auto;
    transition: translate var(--dur-base) var(--ease-spring);
  }
  .pull.following {
    transition: none;
  }
  .indicator {
    position: absolute;
    left: 0;
    right: 0;
    top: -44px;
    height: 44px;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    pointer-events: none;
  }
  .indicator.armed,
  .indicator.syncing {
    color: var(--accent);
  }
  .icon {
    display: flex;
    transition: scale var(--dur-fast) var(--ease-spring);
  }
  .indicator.armed .icon {
    scale: 1.15;
  }
  .indicator.syncing .icon {
    animation: spin 0.9s linear infinite;
  }
  @keyframes spin {
    to {
      rotate: 360deg;
    }
  }
</style>
