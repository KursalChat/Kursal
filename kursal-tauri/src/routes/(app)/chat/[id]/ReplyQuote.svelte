<script lang="ts">
  import { Film, Music, Paperclip } from '@lucide/svelte';
  import { t } from '#lib/i18n/index.js';
  import type { MessageResponse } from '#lib/types.js';
  import { getMessagePreview, mediaKindFromFilename, mediaUrl } from './chat-utils';
  import { getChatContext } from './chatContext.svelte';

  let { msg }: { msg: MessageResponse } = $props();

  const { data } = getChatContext();

  const source = $derived(
    (msg.replyTo ? data.messageIndex.get(msg.replyTo) : undefined) ?? msg.replyPreview ?? null
  );
  const file = $derived(source?.fileDetails ?? null);
  const kind = $derived(file ? mediaKindFromFilename(file.filename) : null);
  const thumb = $derived(
    kind === 'image' && file?.autodownloadPath ? mediaUrl(file.autodownloadPath, 0) : null
  );

  const author = $derived.by(() => {
    if (!source) return t('chat.bubble.replyLabel');
    if (source.direction === 'sent') return t('chat.conversation.you');
    return data.contact?.displayName ?? t('chat.bubble.replyLabel');
  });

  const text = $derived.by(() => {
    if (source) return file ? file.filename : getMessagePreview(source.content);
    // null: the core looked and the original is gone. undefined: it never looked.
    return msg.replyPreview === null
      ? t('chat.bubble.replyUnavailable')
      : t('chat.bubble.replyFallback');
  });

  let thumbFailed = $state(false);
</script>

{#if thumb && !thumbFailed}
  <img
    class="reply-thumb"
    src={thumb}
    alt=""
    loading="lazy"
    decoding="async"
    onerror={() => (thumbFailed = true)}
  />
{:else if kind}
  <span class="reply-icon" aria-hidden="true">
    {#if kind === 'video'}
      <Film size={14} />
    {:else if kind === 'audio'}
      <Music size={14} />
    {:else}
      <Paperclip size={14} />
    {/if}
  </span>
{/if}
<span class="reply-body">
  <span class="reply-label">{author}</span>
  <span class="reply-text" dir="auto">{text}</span>
</span>

<style>
  .reply-thumb {
    width: 30px;
    height: 30px;
    flex-shrink: 0;
    border-radius: 6px;
    object-fit: cover;
  }
  .reply-icon {
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    flex-shrink: 0;
    border-radius: 6px;
    background: color-mix(in srgb, var(--text-primary) 8%, transparent);
  }
  .reply-body {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
  }
  .reply-label {
    font-weight: 600;
    font-size: var(--text-2xs);
    color: var(--accent-hover);
    line-height: 1.2;
  }
  .reply-text {
    opacity: 0.85;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 100%;
    line-height: 1.3;
  }
</style>
