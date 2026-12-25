<script lang="ts">
  import { t } from '#lib/i18n/index.js';
  import { markdownToPlain } from '#lib/utils/text.js';
  import type { MessageResponse } from '#lib/types.js';

  let { messages, name }: { messages: MessageResponse[]; name: string } = $props();

  const latest = $derived(messages.findLast((m) => m.direction === 'received'));
  // History loaded after opening the chat is old news. Only later arrivals are read out.
  let since = Date.now();
  let text = $state('');

  $effect(() => {
    const msg = latest;
    if (!msg || msg.receivedTimestamp <= since) return;
    since = msg.receivedTimestamp;
    text = msg.fileDetails
      ? t('chat.a11y.newFile', { name, file: msg.fileDetails.filename })
      : t('chat.a11y.newMessage', { name, text: markdownToPlain(msg.content).slice(0, 280) });
  });
</script>

<div class="sr-only" aria-live="polite" aria-atomic="true">{text}</div>
