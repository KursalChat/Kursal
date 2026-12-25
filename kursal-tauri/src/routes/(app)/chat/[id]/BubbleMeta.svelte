<script lang="ts">
  import { CheckCheck, CircleAlert, CloudUpload } from '@lucide/svelte';
  import { t } from '#lib/i18n/index.js';
  import Spinner from '#lib/components/Spinner.svelte';
  import type { MessageResponse } from '#lib/types.js';
  import { formatFullTimestamp, formatTime } from '#lib/utils/dateFormat.svelte.js';

  let {
    msg,
    variant = 'corner',
  }: { msg: MessageResponse; variant?: 'corner' | 'inline' | 'overlay' } = $props();

  const TICK_LABEL: Record<string, string> = {
    delivered: 'chat.bubble.statusSent',
    offline_delivered: 'chat.bubble.statusSentOffline',
    read: 'chat.bubble.statusRead',
  };
</script>

<span class={['msg-meta', variant, { sent: msg.direction === 'sent' }]}>
  <time class="msg-time" title={formatFullTimestamp(msg.timestamp)}>
    {formatTime(msg.timestamp)}
  </time>
  {#if msg.direction === 'sent'}
    {#if msg.status === 'sending'}
      <span class="msg-status" aria-label={t('chat.bubble.statusSending')}>
        <Spinner size={11} color="currentColor" />
      </span>
    {:else if msg.status === 'queued' || msg.status === 'queued_in_dht'}
      <span
        class={['msg-status queued', { 'in-dht': msg.status === 'queued_in_dht' }]}
        aria-label={
          msg.status === 'queued' ? t('chat.bubble.statusQueued') : t('chat.bubble.statusUploaded')
        }
      >
        <CloudUpload size={12} />
      </span>
    {:else if TICK_LABEL[msg.status]}
      <!-- One icon for every delivered state, so the second tick can draw in on read. -->
      <span class="msg-status tick" data-status={msg.status} aria-label={t(TICK_LABEL[msg.status])}>
        <CheckCheck size={13} />
      </span>
    {:else if msg.status === 'failed'}
      <span
        class="msg-status"
        aria-label={t('chat.bubble.statusFailed')}
        title={t('chat.bubble.failedHint')}
      >
        <CircleAlert size={12} />
      </span>
    {/if}
  {/if}
</span>

<style>
  /* Sits in the bubble's bottom corner. MessageBubble reserves its width at the
     end of the last text line, so text wraps before reaching it. */
  .msg-meta {
    position: absolute;
    right: 10px;
    bottom: 6px;
    display: inline-flex;
    align-items: center;
    gap: 3px;
    line-height: 1;
    color: var(--text-muted);
    white-space: nowrap;
    user-select: none;
  }
  .msg-meta.inline {
    position: static;
    align-self: flex-end;
    margin: 1px 4px 0 0;
  }
  .msg-meta.sent {
    color: color-mix(in srgb, var(--on-accent) 86%, transparent);
  }
  .msg-meta.overlay {
    right: 6px;
    bottom: 6px;
    z-index: 1;
    padding: 3px 7px;
    border-radius: 999px;
    color: var(--on-media);
    background: rgb(0 0 0 / 0.45);
    backdrop-filter: var(--blur-sm);
    -webkit-backdrop-filter: var(--blur-sm);
    pointer-events: none;
  }
  .msg-time {
    font-size: 10.5px;
    font-variant-numeric: tabular-nums;
  }
  .msg-status {
    display: inline-flex;
    align-items: center;
    line-height: 0;
  }
  .msg-status.queued {
    animation: msg-status-pulse 2.4s ease-in-out infinite;
  }
  .msg-status.queued.in-dht {
    animation: none;
  }
  @keyframes msg-status-pulse {
    0%,
    100% {
      opacity: 0.55;
    }
    50% {
      opacity: 1;
    }
  }

  /* The second stroke is hidden while only delivered, then draws from its short
     end once read. Reversing the dash offset is what makes it start there. */
  .tick :global(path:nth-of-type(2)) {
    stroke-dasharray: 13;
    stroke-dashoffset: 0;
    transition: stroke-dashoffset 420ms var(--ease-out);
  }
  .tick[data-status='delivered'] :global(path:nth-of-type(2)) {
    stroke-dashoffset: -13;
  }
  .tick {
    transition: color 420ms ease;
  }
  .tick[data-status='read'] {
    color: color-mix(in oklab, var(--success) 35%, white);
  }
  @media (prefers-reduced-motion: reduce) {
    .tick,
    .tick :global(path:nth-of-type(2)) {
      transition: none;
    }
  }
</style>
