<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { HTMLButtonAttributes } from 'svelte/elements';

  let {
    title,
    subtitle,
    strong = false,
    active = false,
    leading,
    trailing,
    ...rest
  }: {
    title: string;
    subtitle?: string;
    strong?: boolean;
    active?: boolean;
    leading?: Snippet;
    trailing?: Snippet;
  } & Omit<HTMLButtonAttributes, 'children' | 'title'> = $props();
</script>

<button type="button" class={['list-row', { active }]} {...rest}>
  {#if leading}{@render leading()}{/if}
  <span class="body">
    <span class={['title', { strong }]}>{title}</span>
    {#if subtitle}<span class="subtitle">{subtitle}</span>{/if}
  </span>
  {#if trailing}{@render trailing()}{/if}
</button>

<style>
  .list-row {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    padding: 8px 10px;
    border-radius: var(--radius-md);
    text-align: left;
    transition: background var(--transition);
  }
  @media (hover: hover) {
    .list-row:hover:not(:disabled) {
      background: var(--bg-hover);
    }
  }
  .list-row.active {
    background: var(--accent-dim);
  }
  .list-row:disabled {
    opacity: 0.6;
    cursor: not-allowed;
  }
  .body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .title,
  .subtitle {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .title {
    font-size: 14px;
    font-weight: 500;
    color: var(--text-primary);
  }
  .title.strong {
    font-weight: 600;
  }
  .subtitle {
    font-size: var(--text-xs);
    color: var(--text-muted);
  }
</style>
