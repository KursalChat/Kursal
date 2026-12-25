<script lang="ts">
  import { Bold, Italic, Strikethrough, Code, EyeOff, Link } from '@lucide/svelte';
  import { t } from '#lib/i18n/index.js';
  import type { ComposerFormat } from './composerFormat.svelte';

  let { format, top, left }: { format: ComposerFormat; top: number; left: number } = $props();

  const items = [
    { icon: Bold, key: 'chat.composer.formatBold', hint: '⌘B', run: () => format.wrap('**') },
    { icon: Italic, key: 'chat.composer.formatItalic', hint: '⌘I', run: () => format.wrap('_') },
    {
      icon: Strikethrough,
      key: 'chat.composer.formatStrike',
      hint: '⌘⇧X',
      run: () => format.wrap('~~'),
    },
    { icon: Code, key: 'chat.composer.formatCode', hint: '⌘E', run: () => format.code() },
    {
      icon: EyeOff,
      key: 'chat.composer.formatSpoiler',
      hint: '⌘⇧P',
      run: () => format.wrap('||'),
    },
    { icon: Link, key: 'chat.composer.formatLink', hint: '⌘K', run: () => format.link() },
  ];
</script>

<div
  class="format-bar-floating"
  role="toolbar"
  tabindex="0"
  aria-label={t('chat.composer.markdownAria')}
  style="top: {top}px; left: {left}px;"
  onmousedown={(e) => e.preventDefault()}
>
  {#each items as item (item.key)}
    <button
      class="fmt-btn"
      title="{t(item.key)}  ({item.hint})"
      aria-label={t(item.key)}
      onmousedown={(e) => e.preventDefault()}
      onclick={() => format.pick(item.run)}
    >
      <item.icon size={14} />
    </button>
  {/each}
</div>

<style>
  .format-bar-floating {
    position: fixed;
    z-index: 1000;
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 3px;
    background: var(--surface);
    backdrop-filter: blur(14px) saturate(140%);
    -webkit-backdrop-filter: blur(14px) saturate(140%);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-md);
    box-shadow: 0 6px 20px rgba(0, 0, 0, 0.18);
    width: fit-content;
    animation: fmt-in 160ms cubic-bezier(0.34, 1.56, 0.64, 1);
  }
  @keyframes fmt-in {
    from {
      opacity: 0;
      transform: translateY(4px) scale(0.94);
    }
    to {
      opacity: 1;
      transform: translateY(0) scale(1);
    }
  }
  .fmt-btn {
    width: 28px;
    height: 28px;
    border-radius: var(--radius-sm);
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    transition: all var(--transition);
  }
  @media (hover: hover) {
    .fmt-btn:hover {
      background: var(--bg-hover);
      color: var(--text-primary);
    }
  }
  .fmt-btn:active {
    transform: scale(0.92);
  }
</style>
