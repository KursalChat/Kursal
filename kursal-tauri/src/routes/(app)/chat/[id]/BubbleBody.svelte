<script lang="ts">
  import { ChevronDown, ChevronUp } from '@lucide/svelte';
  import { t } from '#lib/i18n/index.js';
  import { messagesState } from '#lib/state/messages.svelte.js';
  import type { MessageResponse } from '#lib/types.js';
  import MessageAttachment from './MessageAttachment.svelte';
  import {
    renderMarkdown,
    highlightTerm,
    isTransferDone,
    mediaUrl,
    transferPercent as percentOf,
  } from './chat-utils';
  import { getChatContext } from './chatContext.svelte';

  let {
    msg,
    selectable,
    fullBleed = $bindable(false),
  }: { msg: MessageResponse; selectable: boolean; fullBleed?: boolean } = $props();

  const { ui, files, scroll, search } = getChatContext();

  const searchTerm = $derived(search.term);
  const fileOfferState = $derived(files.offerState[msg.id]);
  const progress = $derived(messagesState.transferProgressFor(msg.id));
  const transferDone = $derived(isTransferDone(progress));
  const transferInProgress = $derived(!!progress && !transferDone);
  const transferPercent = $derived(percentOf(progress));
  const mediaVersion = $derived(messagesState.mediaVersionFor(msg.contactId, msg.id));

  // Long messages render clamped so a wall of text can't blow up the list.
  // Tracked by id so a recycled component never inherits another expansion.
  const FOLD_THRESHOLD = 1000;
  let expandedId = $state<string | null>(null);
  const expanded = $derived(expandedId === msg.id);

  function openMedia(path: string, kind: 'image' | 'video', filename: string) {
    ui.openMedia([{ src: mediaUrl(path, mediaVersion), path, kind, filename, msg }], 0);
  }
</script>

<div class={['msg-content', { selectable }]}>
  {#if msg.fileDetails}
    <MessageAttachment
      {msg}
      {mediaVersion}
      {fileOfferState}
      {transferPercent}
      {transferInProgress}
      {transferDone}
      transferRate={transferInProgress ? (progress?.rate ?? null) : null}
      bind:fullBleed
      onAcceptFile={() => void files.accept(msg)}
      onCancelFile={() => void files.cancel(msg)}
      onSaveToDevice={() => void files.saveToDevice(msg)}
      onOpenMedia={openMedia}
      onMediaResize={() => scroll.isScrolledToBottom && scroll.pinBottomFrames(2)}
    />
  {:else}
    <!-- never fold during search: a match could sit below the cut -->
    {const foldable = $derived(msg.content.length > FOLD_THRESHOLD && !searchTerm)}
    <div class={['msg-body', { folded: foldable && !expanded }]} dir="auto">
      {@html searchTerm
        ? highlightTerm(renderMarkdown(msg.content, msg.edited), searchTerm)
        : renderMarkdown(msg.content, msg.edited)}
    </div>
    {#if foldable}
      <button
        class="fold-toggle"
        onclick={(e) => {
          e.stopPropagation();
          expandedId = expanded ? null : msg.id;
        }}
      >
        {#if expanded}
          <ChevronUp size={12} />{t('chat.bubble.showLess')}
        {:else}
          <ChevronDown size={12} />{t('chat.bubble.showMore')}
        {/if}
      </button>
    {/if}
  {/if}
</div>

<style>
  /* 10 lines at the bubble's own line-height, faded out at the cut. */
  .msg-body.folded {
    max-height: calc(1.55em * 10);
    overflow: hidden;
    -webkit-mask-image: linear-gradient(to bottom, #000 78%, transparent 100%);
    mask-image: linear-gradient(to bottom, #000 78%, transparent 100%);
  }
  .fold-toggle {
    display: flex;
    align-items: center;
    gap: 3px;
    margin-top: 3px;
    padding: 0;
    width: fit-content;
    font-size: var(--text-xs);
    font-weight: 600;
    color: var(--accent);
    background: none;
  }
  :global(.bubble.sent) .fold-toggle {
    color: inherit;
    opacity: 0.75;
  }
  @media (hover: hover) {
    .fold-toggle:hover {
      text-decoration: underline;
    }
  }

  .msg-content :global(p),
  .msg-content :global(li) {
    unicode-bidi: plaintext;
  }
  .msg-content :global(p) {
    margin: 0;
  }
  .msg-content :global(mark) {
    background: rgba(255, 213, 74, 0.9);
    color: #1a1300;
    border-radius: 2px;
    padding: 0 1px;
  }
  .msg-content :global(p + p) {
    margin-top: 0.45em;
  }
  .msg-content :global(code) {
    font-family: var(--font-mono);
    font-size: 0.88em;
    background: color-mix(in srgb, currentColor 14%, transparent);
    border-radius: 3px;
    padding: 0.1em 0.35em;
  }
  .msg-content :global(pre code) {
    background: none;
    padding: 0;
    font-size: 1em;
  }
  .msg-content :global(ul),
  .msg-content :global(ol) {
    margin: 0.4em 0 0;
    padding-inline-start: 1.3em;
  }
  .msg-content :global(ol.wide) {
    padding-inline-start: 2.6em;
  }
  .msg-content :global(li) {
    margin: 0.15em 0;
  }
  .msg-content :global(a) {
    color: inherit;
    text-decoration: underline;
    text-underline-offset: 2px;
  }
  :global(.bubble:not(.sent)) .msg-content :global(a) {
    color: var(--accent-hover);
  }
  .msg-content :global(blockquote) {
    border-inline-start: 3px solid currentColor;
    padding-inline-start: 8px;
    margin: 0.3em 0;
    opacity: 0.8;
  }
  .msg-content :global(.edited-tag) {
    font-size: 0.78em;
    opacity: 0.6;
    margin-left: 4px;
    font-style: italic;
  }
  .msg-content :global(.spoiler) {
    background: rgba(128, 128, 128, 0.55);
    color: transparent;
    border-radius: 2px;
    padding: 0 4px;
    cursor: pointer;
    user-select: none;
    transition:
      background 0.18s ease,
      color 0.18s ease;
  }
  @media (hover: hover) {
    .msg-content :global(.spoiler:hover:not(.revealed)) {
      background: rgba(128, 128, 128, 0.7);
    }
  }
  .msg-content :global(.spoiler.revealed) {
    background: color-mix(in srgb, currentColor 14%, transparent);
    color: inherit;
    user-select: text;
  }
  .msg-content :global(.spoiler :is(a, code, strong, em)) {
    color: inherit;
  }
  .msg-content :global(.spoiler.revealed :is(a, code, strong, em)) {
    color: inherit;
  }
  .msg-content :global(.jumbo-emoji) {
    font-size: 2.6em;
    line-height: 1.1;
  }

  .msg-content:not(.selectable) {
    -webkit-touch-callout: none;
  }
</style>
