<script lang="ts">
  import type { Snippet } from 'svelte';
  import { fromAction } from 'svelte/attachments';
  import { fade } from 'svelte/transition';
  import WinstonCard from './WinstonCard.svelte';
  import { layer } from '#lib/state/overlays.svelte.js';

  let {
    title,
    img = '/winston.webp',
    key,
    skipLabel,
    onSkip,
    ctaLabel,
    onCta,
    onClose,
    focusCta = false,
    footer,
    children,
  }: {
    title: string;
    img?: string;
    key?: unknown;
    skipLabel: string;
    onSkip: () => void;
    ctaLabel?: string;
    onCta?: () => void;
    onClose: () => void;
    // Only for a dialog the user asked for. A tip that takes focus steals typing.
    focusCta?: boolean;
    footer?: string;
    children: Snippet;
  } = $props();

  function focusOnMount(node: HTMLElement) {
    if (focusCta) node.focus();
  }
</script>

<div class="backdrop" transition:fade|global={{ duration: 500 }}></div>
{#key key}
  <div class="tip" role="dialog" aria-label={title} {@attach layer(() => ({ onClose }))}>
    <WinstonCard {img} alt="Winston" size={84}>
      <div class="title">{title}</div>
      <div class="body">{@render children()}</div>

      <div class="actions">
        <button class="skip" onclick={onSkip}>{skipLabel}</button>
        {#if ctaLabel && onCta}
          <button class="primary" {@attach fromAction(focusOnMount)} onclick={onCta}>
            {ctaLabel}
          </button>
        {/if}
      </div>

      {#if footer}
        <div class="footer">{footer}</div>
      {/if}
    </WinstonCard>
  </div>
{/key}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 8899;
    pointer-events: none;
    backdrop-filter: blur(2px);
    -webkit-backdrop-filter: blur(2px);
    background: rgba(2, 6, 23, 0.45);
  }

  .tip {
    position: fixed;
    right: calc(22px + var(--safe-right));
    bottom: calc(22px + var(--safe-bottom));
    z-index: 8900;
    max-width: min(400px, calc(var(--safe-w) - 44px));
  }

  .title {
    font-size: 14px;
    font-weight: 700;
    color: var(--text-primary);
    margin-bottom: 6px;
    letter-spacing: -0.01em;
  }
  .body {
    font-size: var(--text-sm);
    line-height: 1.55;
    color: var(--text-secondary);
  }
  .body :global(strong) {
    color: var(--text-primary);
    font-weight: 700;
  }

  .actions {
    margin-top: 12px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  .skip {
    font-size: var(--text-xs);
    font-weight: 600;
    color: var(--text-muted);
    padding: 6px 4px;
    text-align: left;
    transition: color var(--transition);
  }
  @media (hover: hover) {
    .skip:hover {
      color: var(--text-secondary);
    }
  }
  .primary {
    padding: 8px 18px;
    border-radius: var(--radius-md);
    background: var(--accent-solid);
    color: var(--on-accent);
    font-size: var(--text-sm);
    font-weight: 700;
    flex-shrink: 0;
    transition:
      transform var(--transition),
      box-shadow var(--transition),
      background var(--transition);
    box-shadow: 0 4px 14px var(--accent-dim);
  }
  @media (hover: hover) {
    .primary:hover {
      background: var(--accent-solid-hover);
      transform: translateY(-1px);
      box-shadow: 0 8px 22px var(--accent-dim);
    }
  }
  .primary:active {
    transform: translateY(0);
  }

  .footer {
    margin-top: 10px;
    font-size: var(--text-2xs);
    color: var(--text-muted);
  }

  @media (max-width: 768px) {
    .tip {
      right: max(12px, var(--safe-right));
      bottom: calc(12px + var(--safe-bottom));
      left: max(12px, var(--safe-left));
      max-width: none;
    }
  }
</style>
