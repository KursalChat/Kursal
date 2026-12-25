<script lang="ts">
  import { Forward } from '@lucide/svelte';
  import { contactsState } from '#lib/state/contacts.svelte.js';
  import { messagesState } from '#lib/state/messages.svelte.js';
  import { sendFileOffer, sendText } from '#lib/api/messages.js';
  import { log } from '#lib/utils/log.js';
  import { notifyError } from '#lib/utils/errors.js';
  import PickerDialog from '#lib/components/PickerDialog.svelte';
  import ContactPickerRow from '#lib/components/ContactPickerRow.svelte';
  import Spinner from '#lib/components/Spinner.svelte';
  import { t } from '#lib/i18n/index.js';
  import type { ForwardFile } from './chatContext.svelte';

  let {
    content = null,
    file = null,
    onClose,
  }: { content?: string | null; file?: ForwardFile | null; onClose: () => void } = $props();

  let query = $state('');
  let sendingTo = $state<string | null>(null);

  const filtered = $derived.by(() => {
    const q = query.trim().toLowerCase();
    const list = contactsState.messageable;
    return q ? list.filter((c) => c.displayName.toLowerCase().includes(q)) : list;
  });

  async function forwardText(userId: string, text: string) {
    const pendingId = messagesState.appendPendingText(userId, text);
    try {
      const realId = await sendText(userId, text);
      messagesState.replaceId(pendingId, userId, realId);
    } catch (e) {
      if (messagesState.dropPendingText(pendingId, userId)) {
        notifyError(e, 'chat.conversation.errorSendMessage');
      }
    }
  }

  async function forwardFile(userId: string, f: ForwardFile) {
    try {
      const offer = await sendFileOffer(userId, f.path);
      messagesState.appendSentFile(userId, offer, f.filename, f.path);
    } catch (e) {
      notifyError(e, 'chat.conversation.errorSendFile');
    }
  }

  async function forward(userId: string) {
    if (sendingTo) return;
    sendingTo = userId;
    if (file) await forwardFile(userId, file);
    else if (content) await forwardText(userId, content);
    onClose();
  }
</script>

<PickerDialog
  title={t('chat.forward.title')}
  icon={Forward}
  preview={file?.filename ?? content ?? ''}
  bind:query
  searchPlaceholder={t('chat.forward.searchPlaceholder')}
  {onClose}
>
  {#if filtered.length === 0}
    <div class="empty">{t('chat.forward.noContacts')}</div>
  {:else}
    {#each filtered as c (c.userId)}
      <ContactPickerRow contact={c} disabled={!!sendingTo} onclick={() => forward(c.userId)}>
        {#snippet trailing()}
          {#if sendingTo === c.userId}
            <Spinner size={14} />
          {/if}
        {/snippet}
      </ContactPickerRow>
    {/each}
  {/if}
</PickerDialog>

<style>
  .empty {
    padding: 24px 12px;
    text-align: center;
    color: var(--text-muted);
    font-size: var(--text-sm);
  }
</style>
