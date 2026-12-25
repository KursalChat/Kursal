<script lang="ts">
  import { MoreHorizontal } from '@lucide/svelte';
  import { t } from '#lib/i18n/index.js';
  import { topRecents } from '#lib/emoji/index.js';

  let {
    onReact,
    onMore,
    floating = false,
  }: { onReact: (emoji: string) => void; onMore: () => void; floating?: boolean } = $props();

  const DEFAULTS = ['👍', '❤️', '😂', '😮', '😢', '🙏'];
  const COUNT = 6;

  const emojis = $derived.by(() => {
    const out = [...topRecents(COUNT)];
    for (const d of DEFAULTS) {
      if (out.length >= COUNT) break;
      if (!out.includes(d)) out.push(d);
    }
    return out.slice(0, COUNT);
  });
</script>

<div class={['row', { floating }]}>
  {#each emojis as emoji (emoji)}
    <button class="emoji" onclick={() => onReact(emoji)}>{emoji}</button>
  {/each}
  <button class="emoji more" onclick={onMore} aria-label={t('chat.actionSheet.moreEmojiAriaLabel')}>
    <MoreHorizontal size={18} />
  </button>
</div>

<style>
  .row {
    display: flex;
    align-items: center;
    justify-content: space-around;
    gap: 4px;
    padding: 8px 4px;
    background: var(--bg-tertiary);
    border-radius: var(--radius-md);
  }
  .row.floating {
    padding: 4px 6px;
    border-radius: 999px;
    background: var(--bg-secondary);
    border: 1px solid var(--border-light);
    box-shadow: var(--shadow-2);
  }
  .emoji {
    font-size: var(--text-2xl);
    width: 44px;
    height: 44px;
    border-radius: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
    transition:
      background var(--dur-fast) var(--ease-out),
      transform var(--dur-fast) var(--ease-spring);
  }
  .emoji:active {
    background: var(--bg-hover);
    transform: scale(1.15);
  }
  @media (hover: hover) {
    .emoji:hover {
      background: var(--bg-hover);
      transform: scale(1.15);
    }
  }
  .emoji.more {
    color: var(--text-secondary);
    background: var(--bg-hover);
  }
</style>
