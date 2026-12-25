<script lang="ts">
  import { t } from '#lib/i18n/index.js';
  import Avatar from '#lib/components/Avatar.svelte';

  interface Props {
    name: string;
    avatar: string | null | undefined;
    flat: boolean;
  }

  let { name, avatar, flat }: Props = $props();
</script>

<div class={['typing-row', { flat }]} aria-label={t('chat.composer.typingIndicator', { name })}>
  {#if flat}
    <Avatar {name} src={avatar} size={22} />
  {/if}
  <span class="typing-dots"><span></span><span></span><span></span></span>
</div>

<style>
  .typing-row {
    display: inline-flex;
    align-items: center;
    align-self: flex-start;
    margin-top: 6px;
    padding: 13px 15px;
    border-radius: var(--radius-bubble);
    background: var(--bubble-bg);
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.04);
    transform-origin: bottom left;
    animation: typing-in 260ms var(--ease-spring);
  }
  .typing-row.flat {
    gap: 8px;
    margin: 6px 0 0 4px;
    padding: 4px 10px 4px 4px;
    border-radius: var(--radius-md);
    background: var(--bg-hover);
    box-shadow: none;
  }
  .typing-dots {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    color: var(--text-muted);
  }
  .typing-row.flat .typing-dots {
    gap: 3px;
  }
  .typing-dots span {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: currentColor;
    animation: typing-bounce 1.2s ease-in-out infinite;
  }
  .typing-row.flat .typing-dots span {
    width: 4px;
    height: 4px;
  }
  .typing-dots span:nth-child(2) {
    animation-delay: 0.16s;
  }
  .typing-dots span:nth-child(3) {
    animation-delay: 0.32s;
  }
  @keyframes typing-bounce {
    0%,
    60%,
    100% {
      transform: translateY(0);
      opacity: 0.45;
    }
    30% {
      transform: translateY(-3px);
      opacity: 1;
    }
  }
  @keyframes typing-in {
    from {
      opacity: 0;
      transform: scale(0.6);
    }
    to {
      opacity: 1;
      transform: scale(1);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .typing-row,
    .typing-dots span {
      animation: none;
    }
  }
</style>
