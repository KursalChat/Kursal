<script lang="ts">
  import { Download, ImageOff } from '@lucide/svelte';
  import { pathExists } from '#lib/api/fs.js';
  import Spinner from '#lib/components/Spinner.svelte';
  import type { MessageResponse } from '#lib/types.js';
  import { t } from '#lib/i18n/index.js';
  import { messagesState } from '#lib/state/messages.svelte.js';
  import { formatFileSize } from '#lib/utils/bytes.js';
  import { isTransferDone, mediaUrl } from './chat-utils';
  import BubbleMeta from './BubbleMeta.svelte';

  interface Props {
    msgs: MessageResponse[];
    direction: 'sent' | 'received';
    onOpen: (msg: MessageResponse, stack: MessageResponse[]) => void;
    onDownloadAll: (msgs: MessageResponse[]) => void;
    onContextMenu: (e: MouseEvent, msg: MessageResponse) => void;
  }

  let { msgs, direction, onOpen, onDownloadAll, onContextMenu }: Props = $props();

  // Show the first three plus the newest, so a just-sent/received image is
  // always visible (in the 4th slot, under the "+N" overlay) rather than buried
  // behind the oldest four.
  const visible = $derived(
    msgs.length > 4 ? [msgs[0], msgs[1], msgs[2], msgs[msgs.length - 1]] : msgs.slice(0, 4)
  );
  const hiddenCount = $derived(Math.max(0, msgs.length - 4));
  // The "+N" tile stands in for these when something jumps to one of them.
  const hiddenIds = $derived(
    msgs
      .slice(3, -1)
      .map((m) => m.id)
      .join(' ')
  );
  const last = $derived(msgs[msgs.length - 1]);

  const tileKey = (m: MessageResponse) =>
    `${m.id}:${m.fileDetails?.autodownloadPath ?? ''}:${messagesState.mediaVersionFor(m.contactId, m.id)}`;

  // The core only hands out paths that exist, so disk is checked again only when
  // a tile fails to load. A file that exists but won't decode stays a broken tile.
  let gone = $state<Record<string, boolean>>({});
  function onTileError(m: MessageResponse) {
    const path = m.fileDetails?.autodownloadPath;
    if (!path) return;
    const key = tileKey(m);
    pathExists(path)
      .then((ok) => {
        if (!ok) gone[key] = true;
      })
      .catch(() => {});
  }

  type TileState = 'ready' | 'downloading' | 'missing';
  function tileState(m: MessageResponse): TileState {
    const path = m.fileDetails?.autodownloadPath;
    // Sent images are always local, so their thumbnail shows immediately even
    // while the copy uploads to the peer.
    if (m.direction === 'sent') return path ? 'ready' : 'missing';
    const prog = messagesState.transferProgressFor(m.id);
    if (prog && !isTransferDone(prog)) return 'downloading';
    if (!path) return 'missing';
    return gone[tileKey(m)] ? 'missing' : 'ready';
  }

  // A sent photo that is gone from this device has nowhere to be downloaded from.
  const missingMsgs = $derived(
    msgs.filter((m) => m.direction === 'received' && tileState(m) === 'missing')
  );
  const missingBytes = $derived(
    missingMsgs.reduce((sum, m) => sum + (m.fileDetails?.sizeBytes ?? 0), 0)
  );
  const missingSizeLabel = $derived(formatFileSize(missingBytes));

  function handleTile(m: MessageResponse) {
    const state = tileState(m);
    if (state === 'ready') onOpen(m, msgs);
    else if (state === 'missing' && missingMsgs.length > 0) onDownloadAll(missingMsgs);
  }
</script>

<div
  class={['stack', { sent: direction === 'sent' }]}
  role="group"
  aria-label={t('chat.stack.ariaLabel', { count: msgs.length })}
>
  <div class="grid">
    {#each visible as m, i (m.id)}
      {const isOverlay = $derived(hiddenCount > 0 && i === visible.length - 1)}
      {const state = $derived(tileState(m))}
      <button
        class="tile"
        data-msg-id={m.id}
        data-stands-for={isOverlay ? hiddenIds : null}
        oncontextmenu={(e) => onContextMenu(e, m)}
        onclick={() => handleTile(m)}
        aria-label={
          isOverlay
            ? t('chat.stack.moreAriaLabel', { count: hiddenCount + 1 })
            : state === 'missing'
              ? t('chat.stack.notDownloaded')
              : m.fileDetails?.filename
        }
      >
        {#if state === 'downloading'}
          <span class="ph"><Spinner size={18} color="currentColor" /></span>
        {:else if state === 'missing'}
          <span class="ph"><ImageOff size={20} /></span>
        {:else if m.fileDetails?.autodownloadPath}
          <img
            src={mediaUrl(
              m.fileDetails.autodownloadPath,
              messagesState.mediaVersionFor(m.contactId, m.id)
            )}
            alt={m.fileDetails.filename}
            loading="lazy"
            decoding="async"
            onerror={() => onTileError(m)}
          />
        {/if}
        {#if isOverlay}
          <span class="more">+{hiddenCount + 1}</span>
        {/if}
      </button>
    {/each}
    <BubbleMeta msg={last} variant="overlay" />
  </div>

  {#if missingMsgs.length > 0}
    <button class="dl-all" onclick={() => onDownloadAll(missingMsgs)}>
      <Download size={14} />
      <span>{t('chat.stack.downloadAll')}</span>
      {#if missingSizeLabel}
        <span class="dl-size">{missingSizeLabel}</span>
      {/if}
    </button>
  {/if}
</div>

<style>
  .stack {
    display: flex;
    flex-direction: column;
    gap: 3px;
    max-width: 264px;
    width: 100%;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(2, 1fr);
    gap: 3px;
    position: relative;
    border-radius: var(--radius-bubble);
    overflow: hidden;
  }
  .tile {
    position: relative;
    aspect-ratio: 1;
    padding: 0;
    overflow: hidden;
    cursor: pointer;
    background: var(--bg-tertiary);
    border: none;
  }
  .tile::after {
    content: '';
    position: absolute;
    inset: 0;
    background: var(--accent);
    opacity: 0;
    pointer-events: none;
    transition: opacity 0.3s ease;
  }
  .tile:global([data-flash])::after {
    opacity: 0.45;
  }
  .tile img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
    transition: transform var(--transition);
  }
  @media (hover: hover) {
    .tile:hover img {
      transform: scale(1.04);
    }
  }
  .ph {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    background: var(--bg-tertiary);
  }
  .more {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    background: rgba(2, 6, 23, 0.55);
    color: var(--on-media);
    font-size: var(--text-xl);
    font-weight: 700;
    backdrop-filter: blur(2px);
    -webkit-backdrop-filter: blur(2px);
  }
  .dl-all {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    align-self: flex-start;
    padding: 6px 10px;
    border-radius: var(--radius-md);
    background: var(--accent-solid);
    color: var(--on-accent);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
    transition: background var(--transition);
  }
  .stack.sent .dl-all {
    align-self: flex-end;
  }
  @media (hover: hover) {
    .dl-all:hover {
      background: var(--accent-solid-hover);
    }
  }
  .dl-size {
    font-weight: 500;
    font-variant-numeric: tabular-nums;
    opacity: 0.85;
  }
  .dl-size::before {
    content: '·';
    margin-right: 6px;
    opacity: 0.7;
  }
</style>
