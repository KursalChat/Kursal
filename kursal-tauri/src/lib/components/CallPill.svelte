<script lang="ts">
  import { Mic, MicOff, HeadphoneOff, PhoneOff, ChevronUp } from '@lucide/svelte';
  import { t } from '#lib/i18n/index.js';
  import Avatar from '#lib/components/Avatar.svelte';
  import { callState } from '#lib/state/call.svelte.js';
  import { contactsState } from '#lib/state/contacts.svelte.js';
  import { createCallElapsed } from '#lib/utils/callElapsed.svelte.js';
  import { snapDrag } from '#lib/utils/snapDrag.js';

  const PILL_DRAG = {
    storageKey: 'kursal_call_pill_pos',
    fallback: { x: 0.5, y: 0 },
    within: 'viewport',
    margin: 10,
    stopsX: [0, 0.5, 1],
  } as const;

  const contact = $derived(callState.contactId ? contactsState.getById(callState.contactId) : null);

  const phase = $derived(callState.status);
  const isConnected = $derived(phase === 'connected');
  const visible = $derived(
    !callState.expanded &&
      (phase === 'ringing_out' || phase === 'connecting' || phase === 'connected')
  );

  const timer = createCallElapsed(
    () => isConnected,
    () => callState.startedAt
  );

  const label = $derived(
    isConnected
      ? timer.label
      : phase === 'ringing_out'
        ? t('chat.call.ringing')
        : t('chat.call.connecting')
  );

  const live = $derived(callState.peerSpeaking);
</script>

{#if visible && contact}
  <div class="pill" {@attach snapDrag(PILL_DRAG)}>
    <button class="grab" onclick={() => callState.maximize()} aria-label={t('chat.call.expand')}>
      <span class={['ava', { live }]}>
        <Avatar name={contact.displayName} src={contact.avatarPath} size={28} />
        {#if isConnected && callState.peerDeafened}
          <span class="vs-badge" title={t('chat.call.peerDeafened')}>
            <HeadphoneOff size={9} />
          </span>
        {:else if isConnected && callState.peerMuted}
          <span class="vs-badge" title={t('chat.call.peerMuted')}>
            <MicOff size={9} />
          </span>
        {/if}
      </span>
      <span class="info">
        <span class="name">{contact.displayName}</span>
        <span class="time">{label}</span>
      </span>
      <span class="chev"><ChevronUp size={14} /></span>
    </button>
    <div class="quick">
      <button
        class={['mini', { active: callState.muted }]}
        aria-pressed={callState.muted}
        onclick={() => callState.toggleMute()}
        aria-label={callState.muted ? t('chat.call.unmute') : t('chat.call.mute')}
      >
        {#if callState.muted}<MicOff size={15} />{:else}<Mic size={15} />{/if}
      </button>
      <button
        class="mini hangup"
        onclick={() => callState.end()}
        aria-label={t('chat.call.hangup')}
      >
        <PhoneOff size={15} />
      </button>
    </div>
  </div>
{/if}

<style>
  .pill {
    position: fixed;
    top: 0;
    left: 0;
    z-index: 500;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 8px 6px 6px;
    background: var(--surface);
    backdrop-filter: blur(16px) saturate(140%);
    -webkit-backdrop-filter: blur(16px) saturate(140%);
    border: 1px solid var(--border-light);
    border-radius: 999px;
    box-shadow: var(--shadow-2);
    cursor: grab;
    user-select: none;
    -webkit-user-select: none;
    -webkit-touch-callout: none;
    transition:
      translate 0.42s cubic-bezier(0.2, 1.1, 0.3, 1),
      scale 0.18s ease,
      box-shadow 0.18s ease;
    animation: pill-in 0.2s cubic-bezier(0.34, 1.56, 0.64, 1);
  }
  .pill:global([data-dragging]) {
    cursor: grabbing;
    scale: 1.05;
    box-shadow: var(--shadow-3);
  }
  @keyframes pill-in {
    from {
      opacity: 0;
      transform: scale(0.9);
    }
  }
  .grab {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 2px 4px 2px 2px;
    border-radius: 999px;
    cursor: inherit;
    transition: background var(--transition);
  }
  @media (hover: hover) {
    .grab:hover {
      background: var(--bg-hover);
    }
  }
  .ava {
    position: relative;
    display: flex;
    border-radius: 50%;
    transition: box-shadow 0.12s linear;
  }
  .ava.live {
    box-shadow: 0 0 0 2px var(--success);
  }
  .vs-badge {
    position: absolute;
    right: -3px;
    bottom: -3px;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    color: var(--on-accent);
    background: var(--danger);
    border: 1.5px solid var(--surface);
  }
  .info {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 0;
    min-width: 0;
    max-width: 130px;
  }
  .name {
    font-size: var(--text-xs);
    font-weight: 600;
    color: var(--text-primary);
    line-height: 1.25;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 100%;
  }
  .time {
    font-family: var(--font-mono);
    font-size: var(--text-2xs);
    color: var(--accent-hover);
    line-height: 1.2;
    font-variant-numeric: tabular-nums;
  }
  .chev {
    display: flex;
    color: var(--text-muted);
    flex-shrink: 0;
  }
  .quick {
    display: flex;
    gap: 4px;
  }
  .mini {
    position: relative;
    width: 30px;
    height: 30px;
    border-radius: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    background: var(--bg-hover);
    transition:
      background var(--transition),
      color var(--transition),
      transform var(--transition);
  }
  @media (hover: hover) {
    .mini:hover {
      color: var(--text-primary);
    }
  }
  .mini:active {
    transform: scale(0.92);
  }
  .mini.active {
    background: var(--accent-dim);
    color: var(--accent-hover);
  }
  .mini.hangup {
    background: var(--danger);
    color: var(--on-accent);
  }
  @media (hover: hover) {
    .mini.hangup:hover {
      filter: brightness(1.1);
    }
  }

  @media (pointer: coarse) {
    .quick {
      gap: 8px;
    }
    .mini::before {
      content: '';
      position: absolute;
      inset: -7px -4px;
    }
  }

  @media (min-width: 769px) {
    .pill {
      display: none;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .pill {
      transition: none;
      animation: none;
    }
  }
</style>
