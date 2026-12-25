<script lang="ts">
  import { page } from '$app/state';
  import { goto } from '$app/navigation';
  import { browser } from '$app/env';
  import { onMount, tick } from 'svelte';
  import { Paperclip } from '@lucide/svelte';
  import { t } from '#lib/i18n/index.js';
  import { log } from '#lib/utils/log.js';
  import { contactsState } from '#lib/state/contacts.svelte.js';
  import { messagesState } from '#lib/state/messages.svelte.js';
  import { winstonTips } from '#lib/state/winstonTips.svelte.js';
  import { notifications } from '#lib/state/notifications.svelte.js';
  import { viewport } from '#lib/state/viewport.svelte.js';
  import { callState } from '#lib/state/call.svelte.js';
  import { appearanceState } from '#lib/state/appearance.svelte.js';
  import { shareProfile } from '#lib/api/identity.js';
  import { flashSet } from '#lib/utils/flash.svelte.js';
  import { busy } from '#lib/utils/busy.svelte.js';
  import { notifyError } from '#lib/utils/errors.js';
  import type { MessageResponse } from '#lib/types.js';
  import Spinner from '#lib/components/Spinner.svelte';
  import ContextMenu from '#lib/components/ContextMenu.svelte';
  import EmojiPicker from '#lib/components/EmojiPicker.svelte';
  import SecurityCodeModal from '#lib/components/SecurityCodeModal.svelte';
  import ConnectionInfoModal from '#lib/components/ConnectionInfoModal.svelte';
  import ProfileModal from '#lib/components/ProfileModal.svelte';
  import ChatHeader from './ChatHeader.svelte';
  import MessageAnnouncer from './MessageAnnouncer.svelte';
  import PinBar from './PinBar.svelte';
  import UnreadBar from './UnreadBar.svelte';
  import ChatSearchBar from './ChatSearchBar.svelte';
  import MessageBubble from './MessageBubble.svelte';
  import MessageComposer from './MessageComposer.svelte';
  import ShareBanner from './ShareBanner.svelte';
  import ScrollToBottomButton from './ScrollToBottomButton.svelte';
  import DelayedMessagesButton from './DelayedMessagesButton.svelte';
  import MessageList from './MessageList.svelte';
  import AudioPill from './AudioPill.svelte';
  import OfflineQueueBar from './OfflineQueueBar.svelte';
  import QuickReactions from './QuickReactions.svelte';
  import MessageFocus from './MessageFocus.svelte';
  import AttachSheet from './AttachSheet.svelte';
  import ForwardModal from './ForwardModal.svelte';
  import SelectTextModal from './SelectTextModal.svelte';
  import FileConfirmModal from './FileConfirmModal.svelte';
  import MediaViewer from './MediaViewer.svelte';
  import SharedMedia from './SharedMedia.svelte';
  import ProfileQuickActions from './ProfileQuickActions.svelte';
  import {
    emojiPickerPosition,
    isMessageActionable,
    mediaKindFromFilename,
    MAX_MESSAGE_LENGTH,
    PICKER_W,
    type EmojiPickerPos,
  } from './chat-utils';
  import { imageRuns, isStackableImage } from './chat-grouping';
  import { ChatData } from './chatData.svelte';
  import { ChatScroll } from './chatScroll.svelte';
  import { ChatComposer } from './chatComposer.svelte';
  import { ChatFiles } from './chatFiles.svelte';
  import { ChatSearch } from './chatSearch.svelte';
  import { ChatQueue } from './chatQueue.svelte';
  import { ChatAudio } from './chatAudio.svelte';
  import { ChatUi, mediaItemFor, setChatContext, type MediaItem } from './chatContext.svelte';
  import { chatKeydown } from './chatKeys';
  import { messageActions } from './messageActions';
  import { deleteForEveryone, setPinned, toggleReaction } from './messageOps';

  const data = new ChatData();
  const ui = new ChatUi();
  const flash = flashSet();
  const scroll = new ChatScroll(data, () => ui.closePicker());
  const composer: ChatComposer = new ChatComposer(data, scroll, (text, isDraft) =>
    files.offerTextAsFile(text, isDraft)
  );
  const files: ChatFiles = new ChatFiles(data, composer, flash);
  const search = new ChatSearch(data, scroll);
  const queue = new ChatQueue(data);
  const audio = new ChatAudio(data);
  const chat = { data, scroll, composer, files, search, queue, audio, ui, flash };
  setChatContext(chat);

  const contactId = $derived(data.contactId);
  const contact = $derived(data.contact);
  const shareBusy = busy();
  const showShareBanner = $derived(
    browser && contact && !contact.profileShared && !ui.bannerDismissed[contactId]
  );

  $effect(() => {
    void contactId;
    ui.enterChat();
    files.attachOpen = false;
  });

  $effect(() => {
    if (!contact || contact.verified || data.messages.length < 10) return;
    winstonTips.show('verifyContact', () => ui.openModal('security'));
  });

  // Both people are still standing next to each other right after pairing, so
  // this is the only moment the comparison is effortless.
  let verifyPromptedFor: string | null = null;
  $effect(() => {
    if (verifyPromptedFor === contactId || !contact || contact.verified) return;
    if (page.url.searchParams.get('verify') !== '1') return;
    verifyPromptedFor = contactId;
    ui.verifyJustPaired = true;
    ui.openModal('security');
    goto('/chat/' + contactId, { shallow: true, replace: true });
  });

  $effect(() => {
    const onKey = chatKeydown(chat);
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });

  onMount(() => {
    if (contact || contactsState.loading) return;
    const timer = setTimeout(() => {
      if (contactId && !contactsState.getById(contactId)) {
        notifications.push(t('chat.conversation.errorContactNotFound'), 'error');
        goto('/', { replace: true });
      }
    }, 100);
    return () => clearTimeout(timer);
  });

  async function shareQuickProfile() {
    const id = contactId;
    if (!browser || !id) return;
    await shareBusy.run(async () => {
      try {
        await shareProfile(id);
        const target = contactsState.getById(id);
        if (target) contactsState.upsert({ ...target, profileShared: true });
      } catch (e) {
        notifyError(e, 'chat.conversation.errorProfileShare');
      }
    });
  }

  const stackable = (m: MessageResponse) =>
    isStackableImage(
      m,
      (filename) => mediaKindFromFilename(filename) === 'image',
      (msg) => messagesState.reactionsFor(msg.id, msg.contactId).length > 0
    );

  // The profile sheet can sit under the viewer, so both close before acting on the chat.
  async function leaveViewer(then: (item: MediaItem) => void) {
    const item = ui.media?.items[ui.media.index];
    ui.media = null;
    if (ui.modal) ui.closeModal();
    await tick();
    if (item) then(item);
  }

  // The filmstrip and prev/next only walk this batch's already-downloaded images.
  function openStackImage(m: MessageResponse, stack: MessageResponse[]) {
    const items: MediaItem[] = [];
    let index = -1;
    for (const s of stack) {
      const item = mediaItemFor(s);
      if (!item) continue;
      if (s.id === m.id) index = items.length;
      items.push(item);
    }
    ui.openMedia(items, index);
  }

  const menuMsg = $derived(ui.menu ? (data.messageIndex.get(ui.menu.msgId) ?? null) : null);
  const sheetMenu = $derived(viewport.touch || viewport.compact);

  // Touch lifts the pressed message out of the list instead of opening a sheet.
  function focusTarget(menu: { msgId: string; anchor?: HTMLElement | null }): HTMLElement | null {
    if (!viewport.touch) return null;
    const row = scroll.listEl?.querySelector<HTMLElement>(
      `.msg-row[data-msg-id="${CSS.escape(menu.msgId)}"]`
    );
    return row ?? menu.anchor ?? null;
  }

  function menuAnchorRect(): DOMRect | null {
    const m = ui.menu;
    if (!m) return null;
    return m.anchor?.getBoundingClientRect() ?? new DOMRect(m.x, m.y, 0, 0);
  }

  const emojiMsg = $derived(ui.emoji ? (data.messageIndex.get(ui.emoji.msgId) ?? null) : null);
  const emojiPickerPos = $derived(
    ui.emoji?.anchor
      ? emojiPickerPosition(ui.emoji.anchor, window.innerWidth, window.innerHeight)
      : null
  );

  const PICKER_CENTER_STYLE = 'top:50%;left:50%;transform:translate(-50%,-50%);';

  // Only one of top/bottom is set, so the picker keeps the edge facing the
  // message fixed while search results change its height. The geometry is
  // computed against the raw viewport, so the insets are clamped back in here.
  function emojiPickerLayerStyle(pos: EmojiPickerPos): string {
    const vertical =
      pos.bottom !== null
        ? `bottom:max(${pos.bottom}px, calc(var(--safe-bottom) + 8px));`
        : `top:max(${pos.top}px, calc(var(--safe-top) + 8px));`;
    const minLeft = 'calc(var(--safe-left) + 8px)';
    const maxLeft = `max(${minLeft}, calc(100% - var(--safe-right) - ${PICKER_W + 8}px))`;
    return `${vertical}left:clamp(${minLeft}, ${pos.left}px, ${maxLeft});`;
  }

  async function pickEmoji(emoji: string, keepOpen: boolean) {
    if (emojiMsg) await toggleReaction(emojiMsg, emoji);
    if (!keepOpen) ui.closePicker();
  }

  const selectTextMsg = $derived(
    ui.selectTextId ? (data.messageIndex.get(ui.selectTextId) ?? null) : null
  );
</script>

{#if contact}
  <div class="chat" style="--composer-h: {composer.height}px;">
    <ChatHeader
      {contact}
      onOpenProfile={() => ui.openModal('profile')}
      onOpenSecurity={() => ui.openModal('security')}
      onOpenConnection={() => ui.openModal('connection')}
      onSearch={search.show}
    />

    {#key contactId}
      <MessageAnnouncer messages={data.messages} name={contact.displayName} />
    {/key}

    <PinBar
      pinned={messagesState.pinnedFor(contactId)}
      activeId={scroll.activePinId}
      onJump={(id) => void scroll.jumpToPinned(id)}
      onUnpin={(id) => setPinned(contactId, id, false)}
    />

    {#if scroll.unreadBarShown}
      <UnreadBar
        count={data.unreadRunCount}
        onJump={() => void scroll.jumpToUnread()}
        onMarkRead={scroll.markCurrentRead}
      />
    {/if}

    {#if search.open}
      <ChatSearchBar
        query={search.query}
        count={search.matchIds.length}
        current={search.matchPos}
        searching={search.searching}
        onInput={(q) => (search.query = q)}
        onNext={search.next}
        onPrev={search.prev}
        onClose={search.close}
      />
    {/if}

    {#if showShareBanner}
      <ShareBanner
        name={contact.displayName}
        sharing={shareBusy.active}
        onShare={shareQuickProfile}
        onDismiss={() => (ui.bannerDismissed[contactId] = true)}
      />
    {/if}

    <div class="list-area">
      <MessageList
        bind:listEl={scroll.listEl}
        bind:hoveredMessageId={ui.hoveredId}
        {contact}
        messageGroups={data.messageGroups}
        isEmpty={data.visibleMessages.length === 0}
        loading={data.loading}
        gapNotices={data.gapNotices}
        firstUnreadId={data.firstUnreadId}
        loadingOlder={scroll.loadingOlder}
        loadingNewer={scroll.loadingNewer}
        terminated={data.terminated}
        onScroll={scroll.handleScroll}
        imageRuns={(msgs) => imageRuns(msgs, stackable)}
        onOpenStackImage={openStackImage}
        onDownloadStack={files.acceptAll}
        onStackContextMenu={(e, m) => {
          e.preventDefault();
          const stack = (e.currentTarget as HTMLElement).closest<HTMLElement>('.stack');
          const anchor = viewport.touch ? stack : null;
          ui.openMenu(m, { x: e.clientX, y: e.clientY, anchor });
        }}
        onSayHi={() => void composer.sendQuick('👋')}
        onVerify={() => ui.openModal('security')}
        onViewPinned={(id) => void scroll.jumpToPinned(id)}
        keepMountedIds={data.keepMountedIds}
        revealId={scroll.revealId}
      >
        {#snippet msgBubble(msg: MessageResponse, mi: number, groupLen: number, flatMode: boolean)}
          <svelte:boundary onerror={(e) => log.error('Message failed to render:', msg.id, e)}>
            <MessageBubble
              {msg}
              layout={flatMode ? 'flat' : 'bubble'}
              isFirst={mi === 0}
              isLast={mi === groupLen - 1}
            />
            {#snippet failed()}
              <div class="bubble-crash" role="note">{t('chat.bubble.renderFailed')}</div>
            {/snippet}
          </svelte:boundary>
        {/snippet}
      </MessageList>
      <AudioPill />
    </div>

    {#if
      data.visibleMessages.length > 0 &&
      (scroll.farFromBottom || !messagesState.isNewestReached(contactId))
    }
      <ScrollToBottomButton unreadCount={scroll.unreadCount} onClick={scroll.jumpToLatest} />
    {/if}

    <DelayedMessagesButton count={data.delayedCount} onClick={scroll.jumpToEarliestDelayed} />

    <div class="composer-host" bind:this={composer.hostEl}>
      <OfflineQueueBar
        pendingUpload={data.pendingUploadCount}
        inMailbox={data.inMailboxCount}
        flushing={queue.flushing}
        contactName={contact.displayName}
      />

      <MessageComposer {contact} />
    </div>
  </div>

  {#if files.attachOpen}
    <AttachSheet
      onClose={() => (files.attachOpen = false)}
      onPickFiles={files.picked}
      onPickNative={(mode) => void files.pick(mode)}
    />
  {/if}

  {#if menuMsg && ui.menu}
    {const msg = $derived(menuMsg)}
    {const lifted = $derived(focusTarget(ui.menu))}
    {#if lifted}
      {#key ui.menu}
        <MessageFocus
          target={lifted}
          end={msg.direction === 'sent' && appearanceState.layout !== 'flat'}
          title={t('chat.actionSheet.dialogAriaLabel')}
          actions={messageActions(msg, chat, true, menuAnchorRect)}
          onClose={ui.closeMenu}
        >
          {#snippet reactions(dismiss)}
            {#if isMessageActionable(msg.status)}
              <QuickReactions
                floating
                onReact={(emoji) => {
                  dismiss();
                  void toggleReaction(msg, emoji);
                }}
                onMore={() => {
                  dismiss();
                  ui.togglePicker(msg, null);
                }}
              />
            {/if}
          {/snippet}
        </MessageFocus>
      {/key}
    {:else}
      <ContextMenu
        title={t('chat.actionSheet.dialogAriaLabel')}
        actions={messageActions(msg, chat, sheetMenu, menuAnchorRect)}
        x={ui.menu.x}
        y={ui.menu.y}
        flipY={ui.menu.flipY}
        align={ui.menu.align}
        anchor={ui.menu.anchor}
        onClose={ui.closeMenu}
      >
        {#snippet header()}
          {#if isMessageActionable(msg.status)}
            <QuickReactions
              onReact={(emoji) => {
                ui.closeMenu();
                void toggleReaction(msg, emoji);
              }}
              onMore={() => {
                ui.closeMenu();
                ui.togglePicker(msg, null);
              }}
            />
          {/if}
        {/snippet}
      </ContextMenu>
    {/if}
  {/if}

  {#if ui.forwardContent || ui.forwardFile}
    <ForwardModal
      content={ui.forwardContent}
      file={ui.forwardFile}
      onClose={() => {
        ui.forwardContent = null;
        ui.forwardFile = null;
      }}
    />
  {/if}

  {#if selectTextMsg}
    <SelectTextModal text={selectTextMsg.content} onClose={() => (ui.selectTextId = null)} />
  {/if}

  {#if ui.modal === 'security'}
    <SecurityCodeModal
      contactId={contact.userId}
      contactVerified={contact.verified}
      justPaired={ui.verifyJustPaired}
      onClose={ui.closeModal}
    />
  {:else if ui.modal === 'connection'}
    <ConnectionInfoModal {contact} onClose={ui.closeModal} />
  {:else if ui.modal === 'profile'}
    <ProfileModal {contact} onClose={ui.closeModal}>
      {#snippet quickActions()}
        {#if viewport.compact}
          <ProfileQuickActions
            callDisabled={callState.status !== 'idle'}
            onCall={() => {
              ui.closeModal();
              void callState.start(contact.userId);
            }}
            onSearch={() => {
              ui.closeModal();
              // After closeModal hands focus back, so the search field keeps it.
              void tick().then(search.show);
            }}
            onConnection={() => ui.openModal('connection')}
          />
        {/if}
      {/snippet}
      {#key contact.userId}
        <SharedMedia
          contactId={contact.userId}
          onJump={(id) => {
            ui.closeModal();
            void scroll.jumpToMessage(id);
          }}
        />
      {/key}
    </ProfileModal>
  {/if}

  {#if files.dragging}
    <div class="drop-overlay" aria-hidden="true">
      <div class="drop-overlay-inner">
        <Paperclip size={36} />
        <span>{t('chat.conversation.dropFileOverlay')}</span>
      </div>
    </div>
  {/if}

  {#if ui.emoji}
    <div
      class="emoji-picker-layer"
      style={emojiPickerPos ? emojiPickerLayerStyle(emojiPickerPos) : PICKER_CENTER_STYLE}
    >
      <EmojiPicker
        compact
        onSelect={pickEmoji}
        onClose={ui.closePicker}
        autoFocus={!viewport.touch}
      />
    </div>
  {/if}

  {#if ui.media}
    {const media = $derived(ui.media)}
    {const cur = $derived(media.items[media.index])}
    <MediaViewer
      src={cur.src}
      path={cur.path}
      kind={cur.kind}
      filename={cur.filename}
      items={media.items}
      index={media.index}
      onSelect={(i) => (ui.media = { ...media, index: i })}
      onClose={() => (ui.media = null)}
      onPrev={() => ui.stepMedia(-1)}
      onNext={() => ui.stepMedia(1)}
      hasPrev={media.index > 0}
      hasNext={media.index < media.items.length - 1}
      author={cur.msg.direction === 'sent' ? t('chat.conversation.you') : contact.displayName}
      timestamp={cur.msg.timestamp}
      onReply={() => leaveViewer(({ msg }) => composer.startReply(msg))}
      onForward={() => leaveViewer(({ path, filename }) => (ui.forwardFile = { path, filename }))}
      onJump={() => leaveViewer(({ msg }) => void scroll.jumpToMessage(msg.id))}
      onDelete={
        cur.msg.direction === 'sent'
          ? () => leaveViewer(({ msg }) => void deleteForEveryone(msg))
          : undefined
      }
    />
  {/if}

  {#if files.pending.length > 0}
    {#key contactId}
      <FileConfirmModal
        files={files.pending}
        recipient={contact.displayName}
        sending={files.sending}
        maxLength={MAX_MESSAGE_LENGTH}
        initialCaption={files.initialCaption}
        onConfirm={files.confirmSend}
        onCancel={files.cancelSend}
        onRemove={files.remove}
      />
    {/key}
  {/if}
{:else}
  <div class="loading"><Spinner /></div>
{/if}

<style>
  .chat {
    --chat-max: 1000px;
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
    position: relative;
    background: transparent;
    animation: chat-appear 0.18s ease both;
  }
  @keyframes chat-appear {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  .list-area {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .composer-host {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    max-width: var(--chat-max);
    margin-inline: auto;
    padding: 0 max(8px, var(--safe-right)) max(8px, var(--safe-bottom), var(--kb-overlap, 0px))
      max(8px, var(--safe-left));
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 8px;
    pointer-events: none;
    z-index: 12;
  }
  .composer-host::before {
    content: '';
    position: absolute;
    inset: -14px 0 0 0;
    z-index: -1;
    pointer-events: none;
    background: linear-gradient(to top, var(--bg-secondary), transparent);
  }
  .composer-host > :global(*) {
    pointer-events: auto;
  }

  .loading {
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .emoji-picker-layer {
    position: fixed;
    z-index: 250;
    animation: pickerFadeIn 0.12s ease;
  }
  @keyframes pickerFadeIn {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  .drop-overlay {
    position: absolute;
    inset: 0;
    background: var(--surface);
    backdrop-filter: blur(6px);
    -webkit-backdrop-filter: blur(6px);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 220;
    pointer-events: none;
    animation: fadeIn 0.12s ease;
  }
  /* Translucency only where color-mix() exists: a color-mix() value containing
     var() computes to `transparent` on engines without it (Chrome < 111). */
  @supports (background: color-mix(in srgb, red 50%, transparent)) {
    .drop-overlay {
      background: color-mix(in srgb, var(--surface) 85%, transparent);
    }
  }
  .drop-overlay-inner {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    padding: 28px 40px;
    border: 2px dashed var(--accent);
    border-radius: var(--radius-lg);
    background: var(--accent-dim);
    color: var(--accent);
    font-weight: 600;
    font-size: 14px;
  }
  .bubble-crash {
    align-self: flex-start;
    margin: 2px 0;
    padding: 6px 12px;
    border: 1px dashed var(--border);
    border-radius: var(--radius-md);
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-style: italic;
  }
</style>
