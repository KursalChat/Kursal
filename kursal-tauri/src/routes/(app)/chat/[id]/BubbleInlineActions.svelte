<script lang="ts">
  import { RotateCw, Trash2 } from '@lucide/svelte';
  import { t } from '#lib/i18n/index.js';
  import type { MessageResponse } from '#lib/types.js';
  import { deleteLocally, retry } from './messageOps';

  let { msg }: { msg: MessageResponse } = $props();
</script>

<div
  class="inline-actions"
  role="group"
  ontouchstart={(e) => e.stopPropagation()}
  ontouchmove={(e) => e.stopPropagation()}
  ontouchend={(e) => e.stopPropagation()}
  onpointerdown={(e) => e.stopPropagation()}
>
  {#if msg.status === 'failed'}
    <button
      class="inline-action retry"
      onclick={(e) => {
        e.stopPropagation();
        void retry(msg);
      }}
      title={t('chat.bubble.actionRetry')}
      aria-label={t('chat.bubble.actionRetry')}
    >
      <RotateCw size={13} />
    </button>
  {/if}
  <button
    class={['inline-action discard', { queued: msg.status === 'queued' }]}
    onclick={(e) => {
      e.stopPropagation();
      void deleteLocally(msg);
    }}
    title={t('chat.bubble.actionDelete')}
    aria-label={t('chat.bubble.actionDelete')}
  >
    <Trash2 size={13} />
  </button>
</div>

<style>
  /* Beside the bubble rather than below it: toward the chat center for sent
     messages, the chat edge for received. */
  .inline-actions {
    display: inline-flex;
    flex-shrink: 0;
    gap: 4px;
  }
  :global(.bubble-row.sent) > .inline-actions {
    order: -1;
  }
  :global(.msg-row[data-layout='flat']) .inline-actions {
    order: 0;
  }
  .inline-action {
    flex-shrink: 0;
    width: 24px;
    height: 24px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border-radius: var(--radius-sm);
    color: var(--text-secondary);
    transition: all var(--transition);
    animation: inline-discard-in 220ms cubic-bezier(0.22, 1, 0.36, 1);
  }
  .inline-action.discard {
    background: var(--danger-dim);
    color: var(--danger);
  }
  .inline-action.discard.queued {
    background: var(--accent-dim);
  }
  .inline-action.retry {
    background: var(--accent-dim);
  }
  @media (hover: hover) {
    .inline-action:hover {
      background: var(--bg-hover);
      color: var(--text-primary);
    }
    .inline-action.discard:hover {
      color: var(--danger);
    }
  }
  @keyframes inline-discard-in {
    from {
      opacity: 0;
      transform: scale(0.6);
    }
    to {
      opacity: 1;
      transform: scale(1);
    }
  }
</style>
