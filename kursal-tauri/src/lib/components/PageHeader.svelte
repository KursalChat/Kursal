<script lang="ts">
  import type { Snippet } from 'svelte';
  import { ChevronLeft } from '@lucide/svelte';
  import { t } from '#lib/i18n/index.js';

  let {
    onBack,
    inset = 20,
    children,
  }: { onBack?: () => void; inset?: number; children: Snippet } = $props();
</script>

<header class="page-header" data-tauri-drag-region style:--ph-inset="{inset}px">
  {#if onBack}
    <button class="back-btn" onclick={onBack} aria-label={t('common.back')}>
      <ChevronLeft size={20} />
    </button>
  {/if}
  <h2>{@render children()}</h2>
</header>

<style>
  .page-header {
    height: calc(var(--header-height) + var(--safe-top));
    padding: var(--safe-top) max(var(--ph-inset), var(--safe-right)) 0
      max(var(--ph-inset), var(--safe-left));
    display: flex;
    align-items: center;
    background: var(--panel);
    backdrop-filter: blur(20px) saturate(140%);
    -webkit-backdrop-filter: blur(20px) saturate(140%);
    box-shadow: inset 0 -1px 0 var(--panel-border);
    flex-shrink: 0;
  }
  @media (max-width: 768px) {
    :global(html.mac) .page-header {
      padding-left: 78px;
    }
  }
  h2 {
    margin: 0;
    font-size: var(--text-lg);
    font-weight: 700;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .back-btn {
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    width: 34px;
    height: 34px;
    margin-left: -8px;
    margin-right: 2px;
    border-radius: var(--radius-md);
    color: var(--text-secondary);
    -webkit-app-region: no-drag;
  }
  .back-btn:active {
    background: var(--bg-hover);
    color: var(--text-primary);
  }
</style>
