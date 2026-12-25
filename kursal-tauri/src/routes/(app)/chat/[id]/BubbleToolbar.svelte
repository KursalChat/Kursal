<script lang="ts">
  import { Ellipsis, Pencil, Reply, Smile } from '@lucide/svelte';
  import { t } from '#lib/i18n/index.js';
  import type { MessageResponse } from '#lib/types.js';
  import { formatFullTimestamp, formatTime } from '#lib/utils/dateFormat.svelte.js';
  import { getChatContext } from './chatContext.svelte';

  let {
    msg,
    emojiOpen,
    menuOpen,
    showTime,
  }: { msg: MessageResponse; emojiOpen: boolean; menuOpen: boolean; showTime: boolean } = $props();

  const { ui, composer } = getChatContext();

  let moreBtn = $state<HTMLElement | null>(null);

  function toggleMenu(e: MouseEvent) {
    e.stopPropagation();
    if (menuOpen) {
      ui.closeMenu();
      return;
    }
    if (!moreBtn) return;
    const r = moreBtn.getBoundingClientRect();
    ui.openMenu(msg, { x: r.right, y: r.bottom, flipY: r.top, align: 'end', anchor: moreBtn });
  }
</script>

<div class="msg-actions">
  {#if showTime}
    <time class="act-time" title={formatFullTimestamp(msg.timestamp)}>
      {formatTime(msg.timestamp)}
    </time>
  {/if}
  <button
    class={['act-btn', { active: emojiOpen }]}
    title={t('chat.bubble.actionReact')}
    aria-label={t('chat.bubble.actionReact')}
    onmousedown={(e) => e.stopPropagation()}
    onclick={(e) => ui.togglePicker(msg, (e.currentTarget as HTMLElement).getBoundingClientRect())}
  >
    <Smile size={15} />
  </button>
  <button
    class="act-btn"
    title={t('chat.bubble.actionReply')}
    aria-label={t('chat.bubble.actionReply')}
    onclick={() => composer.startReply(msg)}
  >
    <Reply size={15} />
  </button>
  {#if msg.direction === 'sent' && !msg.fileDetails}
    <button
      class="act-btn"
      title={t('chat.bubble.actionEdit')}
      aria-label={t('chat.bubble.actionEdit')}
      onclick={() => composer.startEdit(msg)}
    >
      <Pencil size={15} />
    </button>
  {/if}
  <div class="act-more">
    <button
      bind:this={moreBtn}
      class={['act-btn', { active: menuOpen }]}
      title={t('chat.bubble.actionMore')}
      aria-label={t('chat.bubble.actionMore')}
      aria-haspopup="menu"
      aria-expanded={menuOpen}
      onmousedown={(e) => e.stopPropagation()}
      onclick={toggleMenu}
    >
      <Ellipsis size={15} />
    </button>
  </div>
</div>

<style>
  .msg-actions {
    position: absolute;
    top: 0;
    left: auto;
    right: 4px;
    transform: translateY(-50%);
    z-index: 100;
    display: flex;
    gap: 2px;
    background: var(--surface);
    backdrop-filter: blur(10px);
    -webkit-backdrop-filter: blur(10px);
    padding: 3px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-light);
    box-shadow: 0 6px 18px rgba(0, 0, 0, 0.16);
    opacity: 0;
    animation: fadeInActions 120ms ease forwards;
  }
  @keyframes fadeInActions {
    to {
      opacity: 1;
    }
  }

  .act-time {
    display: flex;
    align-items: center;
    padding: 0 6px 0 5px;
    font-size: 11px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .act-btn {
    width: 30px;
    height: 30px;
    border-radius: var(--radius-sm);
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    transition: all var(--transition);
  }
  @media (hover: hover) {
    .act-btn:hover {
      background: var(--bg-hover);
      color: var(--text-primary);
    }
  }

  .act-btn.active {
    background: var(--accent-dim);
    color: var(--accent-hover);
  }

  .act-more {
    position: relative;
    display: flex;
  }
  @media (max-width: 768px) {
    .msg-actions {
      display: none;
    }
  }
</style>
