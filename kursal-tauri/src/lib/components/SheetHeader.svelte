<script lang="ts">
  import { X, type LucideIcon } from '@lucide/svelte';
  import { t } from '#lib/i18n/index.js';
  import IconButton from './IconButton.svelte';

  let {
    title,
    icon: Icon,
    id,
    divider = false,
    compact = false,
    onClose,
  }: {
    title: string;
    icon?: LucideIcon;
    id?: string;
    divider?: boolean;
    compact?: boolean;
    onClose: () => void;
  } = $props();
</script>

<div class={['head', { divider, compact }]}>
  <h3 {id}>
    {#if Icon}<Icon size={16} />{/if}
    {title}
  </h3>
  <IconButton icon={X} label={t('common.close')} tone="muted" box={30} onclick={onClose} />
</div>

<style>
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 14px 16px 10px;
    flex-shrink: 0;
  }
  .head.divider {
    padding-bottom: 12px;
    border-bottom: 1px solid var(--border-light);
  }
  h3 {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0;
    font-size: 16px;
    font-weight: 700;
    color: var(--text-primary);
  }
  .compact h3 {
    font-size: var(--text-sm);
  }
  h3 :global(svg) {
    color: var(--accent);
  }
</style>
