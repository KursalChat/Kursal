<script lang="ts">
  import type { Snippet } from 'svelte';
  import { Search, type LucideIcon } from '@lucide/svelte';
  import Sheet from './Sheet.svelte';
  import SheetHeader from './SheetHeader.svelte';

  let {
    title,
    icon: TitleIcon,
    preview,
    query = $bindable(''),
    searchPlaceholder,
    maxHeight = 'min(80vh, 100%)',
    onClose,
    children,
  }: {
    title: string;
    icon: LucideIcon;
    preview?: string;
    query?: string;
    searchPlaceholder: string;
    maxHeight?: string;
    onClose: () => void;
    children: Snippet;
  } = $props();
</script>

<Sheet {title} {onClose} width={420} {maxHeight} padding="0" gap="0">
  <SheetHeader {title} icon={TitleIcon} compact {onClose} />

  {#if preview}
    <p class="preview">{preview}</p>
  {/if}

  <div class="search">
    <Search size={14} />
    <input
      type="text"
      placeholder={searchPlaceholder}
      bind:value={query}
      spellcheck="false"
      autocorrect="off"
      autocapitalize="off"
    />
  </div>

  <div class="list">
    {@render children()}
  </div>
</Sheet>

<style>
  .preview {
    margin: 0 16px 10px;
    padding: 8px 10px;
    background: var(--bg-tertiary);
    border-radius: var(--radius-md);
    font-size: var(--text-xs);
    color: var(--text-secondary);
    max-height: 60px;
    overflow: hidden;
    text-overflow: ellipsis;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    word-break: break-word;
  }
  .search {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0 16px 8px;
    padding: 7px 10px;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    color: var(--text-muted);
  }
  .search:focus-within {
    border-color: var(--accent-selected);
  }
  .search input {
    flex: 1;
    min-width: 0;
    background: transparent;
    border: none;
    outline: none;
    color: var(--text-primary);
    font-size: var(--text-sm);
  }
  .list {
    overflow-y: auto;
    padding: 4px 8px 10px;
  }
</style>
