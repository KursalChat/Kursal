<script lang="ts">
  import { onMount } from 'svelte';
  import { FileText, Film, ImageOff } from '@lucide/svelte';
  import { getFileMessages } from '#lib/api/messages.js';
  import { log } from '#lib/utils/log.js';
  import { formatFileSize } from '#lib/utils/bytes.js';
  import { formatDate } from '#lib/utils/dateFormat.svelte.js';
  import { midTruncate } from '#lib/utils/text.js';
  import { t } from '#lib/i18n/index.js';
  import type { MessageResponse } from '#lib/types.js';
  import { mediaKindFromFilename } from './chat-utils';
  import { getChatContext, mediaItemFor, type MediaItem } from './chatContext.svelte';

  let { contactId, onJump }: { contactId: string; onJump: (messageId: string) => void } = $props();

  const { data, ui } = getChatContext();

  const PAGE = 60;

  let loaded = $state<MessageResponse[]>([]);
  let loading = $state(false);
  let exhausted = $state(false);
  let tab = $state<'media' | 'files'>('media');
  let sentinel = $state<HTMLElement | null>(null);

  // The open chat's copy is live: a download finishing while this is open updates it.
  const rows = $derived(loaded.map((m) => data.messageIndex.get(m.id) ?? m));
  const isMedia = (m: MessageResponse) => {
    const kind = mediaKindFromFilename(m.fileDetails?.filename ?? '');
    return kind === 'image' || kind === 'video';
  };
  const media = $derived(rows.filter(isMedia));
  const files = $derived(rows.filter((m) => !isMedia(m)));
  const shown = $derived(tab === 'media' ? media : files);

  async function loadMore() {
    if (loading || exhausted) return;
    loading = true;
    try {
      const before = loaded.length ? loaded[loaded.length - 1].id : null;
      const page = await getFileMessages(contactId, PAGE, before);
      loaded = [...loaded, ...page];
      if (page.length < PAGE) exhausted = true;
    } catch (e) {
      log.error('Loading shared files failed:', e);
      exhausted = true;
    } finally {
      loading = false;
    }
  }

  onMount(() => void loadMore());

  // Reconnects after every page: an observer only reports changes, so a sentinel
  // that stays in view after a short page would never ask for the next one.
  $effect(() => {
    if (!sentinel || exhausted || loading) return;
    const io = new IntersectionObserver((entries) => {
      if (entries.some((e) => e.isIntersecting)) void loadMore();
    });
    io.observe(sentinel);
    return () => io.disconnect();
  });

  function openMedia(m: MessageResponse) {
    const items: MediaItem[] = [];
    let index = -1;
    for (let i = media.length - 1; i >= 0; i--) {
      const item = mediaItemFor(media[i]);
      if (!item) continue;
      if (media[i].id === m.id) index = items.length;
      items.push(item);
    }
    if (index === -1) onJump(m.id);
    else ui.openMedia(items, index);
  }
</script>

{#if rows.length > 0}
  <section class="shared" aria-label={t('profile.shared.title')}>
    <div class="tabs" role="tablist">
      <button
        role="tab"
        aria-selected={tab === 'media'}
        class={{ active: tab === 'media' }}
        onclick={() => (tab = 'media')}
      >
        {t('profile.shared.media')}
        {#if media.length}<span class="count">{media.length}</span>{/if}
      </button>
      <button
        role="tab"
        aria-selected={tab === 'files'}
        class={{ active: tab === 'files' }}
        onclick={() => (tab = 'files')}
      >
        {t('profile.shared.files')}
        {#if files.length}<span class="count">{files.length}</span>{/if}
      </button>
    </div>

    {#if tab === 'media'}
      <div class="grid">
        {#each media as m (m.id)}
          {const item = $derived(mediaItemFor(m))}
          <button
            class="tile"
            onclick={() => openMedia(m)}
            aria-label={item ? m.fileDetails?.filename : t('chat.stack.notDownloaded')}
          >
            {#if item?.kind === 'image'}
              <img src={item.src} alt="" loading="lazy" decoding="async" draggable="false" />
            {:else if item}
              <span class="ph"><Film size={18} /></span>
            {:else}
              <span class="ph"><ImageOff size={18} /></span>
            {/if}
          </button>
        {/each}
      </div>
    {:else}
      <ul class="files">
        {#each files as m (m.id)}
          <li>
            <button class="file" onclick={() => onJump(m.id)}>
              <span class="file-icon"><FileText size={18} /></span>
              <span class="file-info">
                <span class="file-name" title={m.fileDetails?.filename}>
                  {midTruncate(m.fileDetails?.filename ?? '', 28)}
                </span>
                <span class="file-meta">
                  {formatFileSize(m.fileDetails?.sizeBytes ?? 0)} · {formatDate(m.timestamp)}
                </span>
              </span>
            </button>
          </li>
        {/each}
      </ul>
    {/if}

    {#if exhausted && shown.length === 0}
      <p class="empty">
        {tab === 'media' ? t('profile.shared.noMedia') : t('profile.shared.noFiles')}
      </p>
    {/if}
    {#if !exhausted}
      <div class="sentinel" bind:this={sentinel} aria-hidden="true"></div>
    {/if}
  </section>
{/if}

<style>
  .shared {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .tabs {
    display: flex;
    gap: 4px;
    padding: 3px;
    border-radius: var(--radius-md);
    background: var(--bg-tertiary);
    border: 1px solid var(--border);
  }
  .tabs button {
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 7px 8px;
    border-radius: var(--radius-sm);
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-muted);
    transition:
      background var(--transition),
      color var(--transition);
  }
  .tabs button.active {
    background: var(--bg-hover);
    color: var(--text-primary);
  }
  .count {
    font-size: var(--text-2xs);
    font-weight: 500;
    opacity: 0.7;
    font-variant-numeric: tabular-nums;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 3px;
    border-radius: var(--radius-md);
    overflow: hidden;
  }
  .tile {
    aspect-ratio: 1;
    padding: 0;
    border: 0;
    background: var(--bg-hover);
    overflow: hidden;
    cursor: pointer;
  }
  .tile img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
  .ph {
    width: 100%;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
  }
  .files {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .file {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px;
    border-radius: var(--radius-sm);
    text-align: left;
    transition: background var(--transition);
  }
  @media (hover: hover) {
    .file:hover {
      background: var(--bg-hover);
    }
  }
  .file-icon {
    width: 34px;
    height: 34px;
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: var(--radius-sm);
    background: var(--bg-hover);
    color: var(--text-secondary);
  }
  .file-info {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .file-name {
    font-size: var(--text-sm);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .file-meta {
    font-size: var(--text-2xs);
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }
  .empty {
    margin: 0;
    padding: 12px 0;
    text-align: center;
    font-size: var(--text-sm);
    color: var(--text-muted);
  }
  .sentinel {
    height: 1px;
  }
</style>
