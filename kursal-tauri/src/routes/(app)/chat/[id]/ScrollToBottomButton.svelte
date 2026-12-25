<script lang="ts">
  import { t } from '#lib/i18n/index.js';
  import { ChevronDown } from '@lucide/svelte';

  interface Props {
    unreadCount: number;
    onClick: () => void;
  }

  let { unreadCount, onClick }: Props = $props();
</script>

<button class="scroll-to-bottom" onclick={onClick} aria-label={t('chat.conversation.jumpToLatest')}>
  <ChevronDown size={20} />
  {#if unreadCount > 0}
    {#key unreadCount}
      <span class="scroll-badge">{unreadCount > 99 ? '99+' : unreadCount}</span>
    {/key}
  {/if}
</button>

<style>
  .scroll-to-bottom {
    position: absolute;
    right: max(calc(16px + var(--safe-right)), calc((100% - var(--chat-max)) / 2 + 16px));
    bottom: calc(var(--composer-h, 76px) + var(--safe-bottom) + 16px);
    width: 40px;
    height: 40px;
    border-radius: 50%;
    background: var(--surface);
    backdrop-filter: blur(12px);
    -webkit-backdrop-filter: blur(12px);
    border: 1px solid var(--border-light);
    color: var(--text-primary);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    box-shadow: 0 4px 14px rgba(0, 0, 0, 0.12);
    transition:
      transform var(--transition),
      background var(--transition);
    z-index: 15;
    animation: fadeInFab 0.22s cubic-bezier(0.34, 1.56, 0.64, 1);
  }
  @media (hover: hover) {
    .scroll-to-bottom:hover {
      background: var(--bg-hover);
      transform: translateY(-1px);
    }
  }
  .scroll-to-bottom:active {
    transform: scale(0.92);
  }
  @keyframes fadeInFab {
    from {
      opacity: 0;
      transform: translateY(8px);
    }
    to {
      opacity: 1;
      transform: translateY(0);
    }
  }
  .scroll-badge {
    position: absolute;
    top: -7px;
    left: 50%;
    translate: -50% 0;
    background: var(--accent-solid);
    color: var(--on-accent);
    font-size: var(--text-2xs);
    font-weight: 700;
    min-width: 18px;
    height: 18px;
    padding: 0 5px;
    border-radius: 999px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    box-shadow: 0 0 0 2px var(--bg-primary);
    animation: badge-pop 260ms var(--ease-spring);
  }
  @keyframes badge-pop {
    from {
      scale: 0.5;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .scroll-badge {
      animation: none;
    }
  }
</style>
