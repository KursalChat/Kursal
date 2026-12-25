<script lang="ts">
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { Home, RotateCcw } from '@lucide/svelte';
  import Button from './Button.svelte';
  import { t } from '#lib/i18n/index.js';

  let { error, reset }: { error: unknown; reset: () => void } = $props();

  // Leaving the broken screen is the usual way out, so the next one mounts fresh.
  const brokenAt = page.url.href;
  $effect(() => {
    if (page.url.href !== brokenAt) reset();
  });

  const detail = $derived(error instanceof Error ? error.message : String(error));
</script>

<div class="crash" role="alert">
  <h1>{t('error.title')}</h1>
  <p class="message">{t('error.message')}</p>
  {#if detail}
    <p class="detail selectable">{detail}</p>
  {/if}
  <div class="actions">
    <Button variant="secondary" onclick={reset}>
      <RotateCcw size={15} />
      {t('common.tryAgain')}
    </Button>
    <Button variant="primary" onclick={() => goto('/')}>
      <Home size={15} />
      {t('error.backToChats')}
    </Button>
  </div>
</div>

<style>
  .crash {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: calc(24px + var(--safe-top)) 24px calc(24px + var(--safe-bottom));
    text-align: center;
  }
  h1 {
    margin: 0;
    font-size: var(--text-2xl);
    font-weight: 700;
    color: var(--text-primary);
  }
  .message {
    margin: 0;
    max-width: 380px;
    color: var(--text-secondary);
    font-size: 14px;
    line-height: 1.6;
  }
  .detail {
    margin: 4px 0 0;
    max-width: 420px;
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-family: var(--font-mono);
    word-break: break-word;
  }
  .actions {
    display: flex;
    gap: 8px;
    margin-top: 16px;
  }
</style>
