<script lang="ts">
  import { t } from '#lib/i18n/index.js';
  import { messagesState } from '#lib/state/messages.svelte.js';
  import { profileState } from '#lib/state/profile.svelte.js';
  import type { MessageResponse } from '#lib/types.js';
  import { getChatContext } from './chatContext.svelte';
  import { toggleReaction } from './messageOps';

  let { msg, disabled }: { msg: MessageResponse; disabled: boolean } = $props();

  const { data } = getChatContext();

  const reactions = $derived(messagesState.reactionsFor(msg.id, msg.contactId));
  const userId = $derived(profileState.userId || '');
  const peerName = $derived(data.contact?.displayName ?? '');

  // Bounds the chip row so a peer spamming distinct emoji can't grow the message
  // unboundedly. Display-only; the queued reactions still exist in the backend.
  const MAX_VISIBLE_REACTIONS = 20;
  const visibleReactions = $derived(reactions.slice(0, MAX_VISIBLE_REACTIONS));
  const hiddenReactionCount = $derived(Math.max(0, reactions.length - MAX_VISIBLE_REACTIONS));

  function reactedByLabel(userIds: string[]): string {
    return userIds.map((id) => (id === userId ? t('chat.conversation.you') : peerName)).join(', ');
  }
</script>

{#if reactions.length > 0}
  <div class="reactions">
    {#each visibleReactions as reaction (reaction.emoji)}
      <button
        class={['reaction-chip', { mine: reaction.userIds.includes(userId) }]}
        {disabled}
        aria-pressed={reaction.userIds.includes(userId)}
        title={reactedByLabel(reaction.userIds)}
        aria-label={t('chat.bubble.reactionLabel', {
          emoji: reaction.emoji,
          count: reaction.userIds.length,
        })}
        onclick={() => void toggleReaction(msg, reaction.emoji)}
      >
        <span class="rem">{reaction.emoji}</span>
        {#if reaction.userIds.length > 1}
          <span class="rcount">{reaction.userIds.length}</span>
        {/if}
      </button>
    {/each}
    {#if hiddenReactionCount > 0}
      <span
        class="reaction-chip overflow"
        title={t('chat.bubble.reactionOverflow', { count: hiddenReactionCount })}
      >
        <span class="rcount">+{hiddenReactionCount}</span>
      </span>
    {/if}
  </div>
{/if}

<style>
  /* Overlaps the bubble's bottom edge by 4px, which stops short of the time.
     On a short bubble the chips reach the corner it sits in. */
  .reactions {
    position: relative;
    z-index: 3;
    align-self: flex-start;
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    max-width: 100%;
    margin-top: -7px;
    padding: 0 8px;
  }
  /* flat collapses .bubble-anchor to a block, so restate the stack spacing. */
  :global(.msg-row[data-layout='flat']) .reactions {
    margin-top: 2px;
    padding: 0 2px;
  }
  .reaction-chip {
    background: var(--bg-tertiary);
    border: 1px solid var(--border);
    border-radius: 999px;
    padding: 2px 7px;
    min-height: 22px;
    box-shadow: 0 1px 3px rgb(0 0 0 / 0.18);
    cursor: pointer;
    transition: transform 180ms cubic-bezier(0.34, 1.56, 0.64, 1);
    user-select: none;
    display: inline-flex;
    align-items: center;
    gap: 3px;
    line-height: 1.2;
    animation: reaction-pop 220ms cubic-bezier(0.34, 1.56, 0.64, 1);
  }
  .reaction-chip:disabled {
    cursor: default;
    opacity: 0.55;
  }
  @media (hover: hover) {
    .reaction-chip:disabled:hover {
      transform: none;
    }
  }
  .reaction-chip.overflow {
    cursor: default;
  }
  @keyframes reaction-pop {
    from {
      transform: scale(0.7);
      opacity: 0;
    }
    to {
      transform: scale(1);
      opacity: 1;
    }
  }
  @media (hover: hover) {
    .reaction-chip:hover {
      transform: scale(1.15);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .reaction-chip {
      animation: none;
      transition: none;
    }
    @media (hover: hover) {
      .reaction-chip:hover {
        transform: none;
      }
    }
  }
  .reaction-chip.mine {
    background: color-mix(in srgb, var(--accent) 16%, var(--bg-secondary));
    border-color: color-mix(in srgb, var(--accent) 45%, transparent);
  }
  .reaction-chip.mine .rcount {
    color: var(--accent-hover);
    font-weight: 700;
  }
  .rem {
    font-size: var(--text-md);
    line-height: 1;
  }
  .rcount {
    font-size: var(--text-xs);
    color: var(--text-muted);
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
</style>
