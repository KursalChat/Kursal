<script lang="ts">
  import { goto } from '$app/navigation';
  import { notifyError } from '#lib/utils/errors.js';
  import {
    UserPlus,
    Settings as SettingsIcon,
    MessageSquare,
    Search,
    Check,
    Archive,
    ChevronDown,
    ChevronRight,
    Mic,
    MicOff,
    Headphones,
    HeadphoneOff,
    CircleAlert,
    RotateCcw,
  } from '@lucide/svelte';
  import { connectionLabel } from '#lib/utils/connectionLabel.js';
  import { contactsState } from '#lib/state/contacts.svelte.js';
  import { messagesState } from '#lib/state/messages.svelte.js';
  import { profileState } from '#lib/state/profile.svelte.js';
  import { archivedConvosState } from '#lib/state/archivedConvos.svelte.js';
  import { viewport } from '#lib/state/viewport.svelte.js';
  import { OS, isMobile } from '#lib/api/window.js';
  import { truncate } from '#lib/utils/text.js';
  import { contactActions } from '#lib/utils/contactActions.js';
  import { arrowNav } from '#lib/utils/arrowNav.js';
  import Avatar from '#lib/components/Avatar.svelte';
  import IconButton from '#lib/components/IconButton.svelte';
  import Badge from '#lib/components/Badge.svelte';
  import ContactRow from '#lib/components/ContactRow.svelte';
  import ContextMenu from '#lib/components/ContextMenu.svelte';
  import HomeHeader from '#lib/components/home/HomeHeader.svelte';
  import PullToSync from '#lib/components/PullToSync.svelte';
  import CallDock from '#lib/components/CallDock.svelte';
  import { callState } from '#lib/state/call.svelte.js';
  import OfflineSyncIndicator from '#lib/components/OfflineSyncIndicator.svelte';
  import type { ContactResponse, ConnectionChangedPayload } from '#lib/types.js';
  import { t } from '#lib/i18n/index.js';
  import { log } from '#lib/utils/log.js';

  interface Props {
    contacts: ContactResponse[];
    currentChatId: string | undefined;
    onOpenCommand: () => void;
  }

  let { contacts, currentChatId, onOpenCommand }: Props = $props();

  const totalUnread = $derived(messagesState.totalUnread());
  const searchHint = OS === 'macos' ? '⌘K' : 'Ctrl K';

  const activeContacts = $derived(contacts.filter((c) => !archivedConvosState.has(c.userId)));
  const archivedList = $derived(contacts.filter((c) => archivedConvosState.has(c.userId)));
  const archivedUnread = $derived(
    archivedList.reduce((n, c) => n + messagesState.unreadFor(c.userId), 0)
  );
  let showArchived = $state(false);

  // Audio device pickers live in the bottom user panel (mic = input, speaker = output).
  let audioMenu = $state<null | 'input' | 'output'>(null);
  const audioDevices = $derived(callState.devices);

  function toggleAudioMenu(kind: 'input' | 'output') {
    if (audioMenu === kind) {
      audioMenu = null;
      return;
    }
    audioMenu = kind;
    callState.refreshDevices();
  }

  function pickDevice(kind: 'input' | 'output', name: string | null) {
    callState.selectDevice(kind, name);
    audioMenu = null;
  }

  // Close the device dropdown on any pointer press outside the controls.
  // pointerdown fires before click, and the toggle lives inside .self-controls,
  // so opening/closing via the chevron never self-cancels.
  function onWindowPointerDown(e: PointerEvent) {
    if (!audioMenu) return;
    if ((e.target as HTMLElement)?.closest('.self-controls')) return;
    audioMenu = null;
  }

  function handleAddContact() {
    goto('/add-contact');
  }

  function handleSettings() {
    goto('/settings');
  }

  function getLastMessageTs(contactId: string): number {
    return Math.max(
      messagesState.lastTimestampFor(contactId),
      contactsState.lastMessageAt(contactId)
    );
  }

  function getStatusLabel(
    status: ConnectionChangedPayload['status'] | undefined,
    contactId?: string
  ): string {
    return connectionLabel(status, contactId ? contactsState.lastSeenAt(contactId) : null);
  }

  let sidebarEl: HTMLElement;
  let collapsed = $state(false);

  // Written straight to the style so scrolling never re-renders the sidebar.
  function onListScroll(e: Event) {
    if (!viewport.compact) return;
    const top = (e.currentTarget as HTMLElement).scrollTop;
    sidebarEl.style.setProperty('--collapse', String(Math.min(1, Math.max(0, (top - 8) / 32))));
    collapsed = top > 8;
  }

  let contactMenu = $state<{ userId: string; x: number; y: number; flipY?: number } | null>(null);

  let renamingId = $state<string | null>(null);
  let renameValue = $state('');

  function startRename(userId: string) {
    renameValue = contactsState.aliasFor(userId) ?? '';
    renamingId = userId;
    contactMenu = null;
  }

  async function commitRename(userId: string) {
    try {
      await contactsState.setAlias(userId, renameValue);
    } catch (e) {
      notifyError(e, 'profile.errorNickname');
    }
    renamingId = null;
  }
</script>

<svelte:window onpointerdown={onWindowPointerDown} />

<aside class={['sidebar', { collapsed }]} bind:this={sidebarEl}>
  <div class="sidebar-header" data-tauri-drag-region>
    <button class="brand" onclick={() => goto('/')}>
      <h1>{t('layout.appName')}<span class="prompt">:~$</span></h1>
    </button>
    <div class="header-actions">
      <IconButton
        icon={UserPlus}
        label={t('layout.addContact')}
        size={17}
        box={viewport.compact ? 38 : 34}
        onclick={handleAddContact}
        data-tour="add-contact-btn"
      />
      <IconButton
        icon={SettingsIcon}
        label={t('layout.settings')}
        size={17}
        box={viewport.compact ? 38 : 34}
        onclick={handleSettings}
      />
    </div>
  </div>

  {#if !viewport.compact}
    {@render searchTrigger()}
  {/if}

  <div class="contacts-list" {@attach arrowNav('.contact-row')} onscroll={onListScroll}>
    <PullToSync enabled={viewport.compact && viewport.touch}>
      {#if viewport.compact}
        <div class="large-title" aria-hidden="true">
          {t('layout.appName')}<span class="prompt">:~$</span>
        </div>
        {@render searchTrigger()}
        <HomeHeader />
      {/if}
      {#if contactsState.loading}
        <div class="skeleton-list" aria-label={t('layout.loadingContacts')}>
          {#each Array(5) as _, i}
            <div class="skeleton-row" style="animation-delay: {i * 80}ms">
              <div class="sk-avatar"></div>
              <div class="sk-meta">
                <div class="sk-line sk-name"></div>
                <div class="sk-line sk-preview"></div>
              </div>
            </div>
          {/each}
        </div>
      {:else if contactsState.loadFailed}
        <div class="empty-state column" role="alert">
          <div class="empty-glyph"><CircleAlert size={24} /></div>
          <span>{t('layout.contactsLoadError')}</span>
          <button class="empty-cta" onclick={() => void contactsState.load()}>
            <RotateCcw size={14} />
            {t('common.tryAgain')}
          </button>
        </div>
      {:else if contactsState.contacts.length === 0}
        <div class="empty-state column">
          <div class="empty-glyph"><MessageSquare size={24} /></div>
          <span>{t('layout.noContacts')}</span>
          <button class="empty-cta" onclick={handleAddContact} data-tour="add-contact-empty">
            <UserPlus size={14} />
            {t('layout.addFirstContact')}
          </button>
        </div>
      {:else}
        {#snippet contactRow(contact: ContactResponse, ci: number)}
          <svelte:boundary onerror={(e) => log.error('Contact row failed:', contact.userId, e)}>
            <ContactRow
              {contact}
              index={ci}
              active={currentChatId === contact.userId}
              statusLabel={getStatusLabel(
                contactsState.connectionStatus[contact.userId],
                contact.userId
              )}
              lastMessageTs={getLastMessageTs(contact.userId)}
              renaming={renamingId === contact.userId}
              bind:renameValue
              onOpen={() => {
                if (contactMenu) return;
                goto('/chat/' + contact.userId);
              }}
              onOpenMenu={(x, y, flipY) => (contactMenu = { userId: contact.userId, x, y, flipY })}
              onCommitRename={() => void commitRename(contact.userId)}
              onCancelRename={() => (renamingId = null)}
            />
            {#snippet failed()}{/snippet}
          </svelte:boundary>
        {/snippet}

        {#each activeContacts as contact, ci (contact.userId)}
          {@render contactRow(contact, ci)}
        {/each}

        {#if archivedList.length > 0}
          <button class="archived-header" onclick={() => (showArchived = !showArchived)}>
            <Archive size={13} />
            <span>{t('layout.archived')} ({archivedList.length})</span>
            {#if archivedUnread > 0}
              <Badge count={archivedUnread} />
            {/if}
            <ChevronDown
              size={14}
              style="margin-left: auto; transform: rotate({showArchived
                ? 0
                : -90}deg); transition: transform 150ms ease"
            />
          </button>
          {#if showArchived}
            {#each archivedList as contact, ci (contact.userId)}
              {@render contactRow(contact, ci)}
            {/each}
          {/if}
        {/if}
      {/if}
    </PullToSync>
  </div>

  <div class="sync-slot">
    <OfflineSyncIndicator />
  </div>

  <div class="dock-slot">
    <CallDock />
  </div>

  <div class="user-panel">
    <button
      class="user-identity"
      onclick={() => goto(isMobile ? '/settings?cat=account' : '/settings')}
      aria-label={isMobile ? t('layout.openAccount') : t('layout.openSettings')}
    >
      <div class="user-avatar">
        <Avatar name={profileState.displayName} src={profileState.avatarPath} size={36} />
        {#if totalUnread > 0}
          <span class="total-badge"><Badge count={totalUnread} size="sm" ring /></span>
        {/if}
      </div>
      <div class="user-info">
        <span class="user-name">{profileState.displayName}</span>
        {#if !isMobile}
          <span class="user-id">
            {profileState.peerId ? truncate(profileState.peerId, 11) : '…'}
          </span>
        {/if}
      </div>
      {#if isMobile}
        <span class="user-go"><ChevronRight size={16} /></span>
      {/if}
    </button>

    {#if !isMobile}
      <div class="self-controls">
        <div class={['ctl-grp', { on: callState.muted }]}>
          <button
            class="ctl-tgl"
            aria-pressed={callState.muted}
            aria-label={callState.muted ? t('chat.call.unmute') : t('chat.call.mute')}
            title={callState.muted ? t('chat.call.unmute') : t('chat.call.mute')}
            onclick={() => callState.toggleMute()}
          >
            {#if callState.muted}<MicOff size={16} />{:else}<Mic size={16} />{/if}
          </button>
          {#if !isMobile}
            <button
              class={['ctl-dd', { open: audioMenu === 'input' }]}
              aria-label={t('chat.call.microphone')}
              title={t('chat.call.microphone')}
              onclick={() => toggleAudioMenu('input')}
            >
              <ChevronDown size={12} />
            </button>
            {#if audioMenu === 'input'}
              {@render deviceMenu(
                'input',
                audioDevices?.inputs ?? [],
                audioDevices?.selectedInput ?? null
              )}
            {/if}
          {/if}
        </div>

        <div class={['ctl-grp', { on: callState.deafened }]}>
          <button
            class="ctl-tgl"
            aria-pressed={callState.deafened}
            aria-label={callState.deafened ? t('chat.call.undeafen') : t('chat.call.deafen')}
            title={callState.deafened ? t('chat.call.undeafen') : t('chat.call.deafen')}
            onclick={() => callState.toggleDeafen()}
          >
            {#if callState.deafened}<HeadphoneOff size={16} />{:else}<Headphones size={16} />{/if}
          </button>
          {#if !isMobile}
            <button
              class={['ctl-dd', { open: audioMenu === 'output' }]}
              aria-label={t('chat.call.output')}
              title={t('chat.call.output')}
              onclick={() => toggleAudioMenu('output')}
            >
              <ChevronDown size={12} />
            </button>
            {#if audioMenu === 'output'}
              {@render deviceMenu(
                'output',
                audioDevices?.outputs ?? [],
                audioDevices?.selectedOutput ?? null
              )}
            {/if}
          {/if}
        </div>
      </div>
    {/if}
  </div>
</aside>

{#snippet searchTrigger()}
  <button class="search-trigger" onclick={onOpenCommand}>
    <Search size={14} />
    <span class="search-trigger-text">{t('layout.searchPlaceholder')}</span>
    {#if !isMobile}
      <kbd class="search-kbd">{searchHint}</kbd>
    {/if}
  </button>
{/snippet}

{#snippet deviceMenu(kind: 'input' | 'output', items: string[], selected: string | null)}
  <div class="ctl-menu">
    <button class={['ctl-opt', { sel: selected === null }]} onclick={() => pickDevice(kind, null)}>
      <span>{t('chat.call.systemDefault')}</span>
      {#if selected === null}<Check size={13} />{/if}
    </button>
    {#each items as name}
      <button
        class={['ctl-opt', { sel: selected === name }]}
        onclick={() => pickDevice(kind, name)}
      >
        <span>{name}</span>
        {#if selected === name}<Check size={13} />{/if}
      </button>
    {/each}
    {#if items.length === 0}
      <div class="ctl-empty">{t('chat.call.noDevices')}</div>
    {/if}
  </div>
{/snippet}

{#if contactMenu}
  {const menu = $derived(contactMenu)}
  <ContextMenu
    actions={contactActions(menu.userId, () => startRename(menu.userId))}
    title={contactsState.getById(menu.userId)?.displayName ?? ''}
    x={menu.x}
    y={menu.y}
    flipY={menu.flipY}
    onClose={() => (contactMenu = null)}
  />
{/if}

<style>
  .sidebar {
    width: var(--sidebar-width);
    padding-left: var(--safe-left);
    background: var(--panel);
    backdrop-filter: blur(24px) saturate(140%);
    -webkit-backdrop-filter: blur(24px) saturate(140%);
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    box-shadow: inset -1px 0 0 var(--panel-border);
    overflow: hidden;
  }

  .sidebar-header {
    height: calc(var(--header-height) + var(--safe-top));
    padding: var(--safe-top) 12px 0;
    display: flex;
    align-items: center;
    justify-content: space-between;
    border-bottom: 1px solid var(--border);
    flex-shrink: 0;
  }

  :global(html.mac) .sidebar-header {
    padding-left: 78px;
  }

  .sidebar-header :global(button) {
    -webkit-app-region: no-drag;
  }

  .sidebar-header h1 {
    font-size: var(--text-lg);
    font-weight: 700;
    letter-spacing: -0.02em;
  }
  .brand {
    -webkit-app-region: no-drag;
    text-align: left;
  }
  @media (hover: hover) {
    .brand:hover .prompt {
      color: var(--accent-hover);
    }
  }
  .prompt {
    color: var(--accent);
    font-weight: 600;
    font-family: var(--font-mono);
  }

  .header-actions {
    display: flex;
    gap: 2px;
  }

  /* Search trigger (opens command palette) */
  .search-trigger {
    display: flex;
    align-items: center;
    gap: 6px;
    width: calc(100% - 20px);
    margin: 8px 10px 4px;
    padding: 7px 10px;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    color: var(--text-muted);
    transition:
      border-color var(--transition),
      background var(--transition);
    text-align: left;
  }
  @media (hover: hover) {
    .search-trigger:hover {
      border-color: var(--accent-selected);
      background: var(--bg-hover);
    }
  }
  .search-trigger-text {
    flex: 1;
    min-width: 0;
    font-size: var(--text-sm);
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .search-kbd {
    flex-shrink: 0;
    font-family: var(--font-mono);
    font-size: 10.5px;
    font-weight: 600;
    color: var(--text-muted);
    background: var(--bg-tertiary);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-sm);
    padding: 1px 5px;
    line-height: 1.4;
  }

  /* Contact list */
  .contacts-list {
    flex: 1;
    overflow-y: auto;
    padding: 6px 8px 8px;
    display: flex;
    flex-direction: column;
  }
  .large-title {
    display: none;
  }

  .empty-state {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 24px 12px;
    color: var(--text-muted);
    font-size: var(--text-sm);
  }

  .skeleton-list {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 2px 0;
  }
  .skeleton-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 9px 10px;
    opacity: 0;
    animation: sk-fade 0.4s ease forwards;
  }
  @keyframes sk-fade {
    to {
      opacity: 1;
    }
  }
  .sk-avatar {
    width: 42px;
    height: 42px;
    border-radius: 50%;
    flex-shrink: 0;
  }
  .sk-meta {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 7px;
  }
  .sk-line {
    height: 9px;
    border-radius: 999px;
  }
  .sk-name {
    width: 55%;
  }
  .sk-preview {
    width: 80%;
    height: 8px;
  }
  .sk-avatar,
  .sk-line {
    background: linear-gradient(
      90deg,
      var(--bg-hover) 25%,
      color-mix(in srgb, var(--bg-hover) 50%, var(--text-muted) 12%) 37%,
      var(--bg-hover) 63%
    );
    background-size: 400% 100%;
    animation: sk-shimmer 1.4s ease-in-out infinite;
  }
  @keyframes sk-shimmer {
    0% {
      background-position: 100% 0;
    }
    100% {
      background-position: 0 0;
    }
  }
  .empty-state.column {
    flex-direction: column;
    padding: 40px 16px;
    text-align: center;
  }
  .empty-glyph {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 56px;
    height: 56px;
    border-radius: 50%;
    color: var(--accent);
    margin-bottom: 4px;
  }
  .empty-glyph::after {
    content: '';
    position: absolute;
    inset: -8px;
    border-radius: 50%;
    background: radial-gradient(circle, var(--accent-dim), transparent 70%);
    z-index: -1;
  }
  .empty-cta {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin-top: 8px;
    padding: 8px 14px;
    border-radius: 999px;
    background: var(--accent-dim);
    color: var(--accent-hover);
    font-size: var(--text-xs);
    font-weight: 600;
    transition: background var(--transition);
  }
  @media (hover: hover) {
    .empty-cta:hover {
      background: color-mix(in srgb, var(--accent) 22%, transparent);
    }
  }

  .total-badge {
    position: absolute;
    top: -4px;
    right: -5px;
    display: flex;
  }

  /* User panel */
  .user-panel {
    width: 100%;
    min-height: 49px;
    padding: 0 8px 0 0;
    border-top: 1px solid var(--border);
    display: flex;
    align-items: center;
    flex-shrink: 0;
    transition: background var(--transition);
  }
  /* Full-bleed: hovering the identity button tints the entire footer row,
     border to border, so the highlight also runs behind the call controls.
     The panel paints it (not the button) because the button only spans the
     left part of the row. */
  @media (hover: hover) {
    .user-panel:has(.user-identity:hover) {
      background: var(--bg-hover);
    }
  }
  .user-identity {
    flex: 1;
    min-width: 0;
    align-self: stretch;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 8px 6px 12px;
    background: transparent;
    text-align: left;
  }
  .user-go {
    display: flex;
    margin-left: auto;
    color: var(--text-muted);
  }

  .self-controls {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }
  .ctl-grp {
    position: relative;
    display: flex;
    align-items: stretch;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
  }
  .ctl-grp.on {
    background: var(--accent-dim);
    border-color: color-mix(in srgb, var(--accent) 40%, transparent);
  }
  .ctl-tgl {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 30px;
    height: 32px;
    color: var(--text-secondary);
    transition: color var(--transition);
  }
  .ctl-grp.on .ctl-tgl {
    color: var(--accent-hover);
  }
  @media (hover: hover) {
    .ctl-tgl:hover {
      color: var(--text-primary);
    }
  }
  .ctl-dd {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    color: var(--text-muted);
    border-left: 1px solid var(--border);
    transition:
      color var(--transition),
      background var(--transition);
  }
  .ctl-dd.open {
    color: var(--text-primary);
    background: var(--bg-hover);
  }
  @media (hover: hover) {
    .ctl-dd:hover {
      color: var(--text-primary);
      background: var(--bg-hover);
    }
  }
  .ctl-menu {
    position: absolute;
    bottom: calc(100% + 6px);
    right: 0;
    min-width: 180px;
    max-width: 240px;
    max-height: 220px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 1px;
    padding: 4px;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-3);
    z-index: 30;
  }
  .ctl-opt {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    padding: 6px 8px;
    border-radius: var(--radius-sm);
    color: var(--text-secondary);
    text-align: left;
    transition: background var(--transition);
  }
  @media (hover: hover) {
    .ctl-opt:hover {
      background: var(--bg-hover);
      color: var(--text-primary);
    }
  }
  .ctl-opt.sel {
    color: var(--accent-hover);
  }
  .ctl-opt span {
    font-size: var(--text-2xs);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .ctl-empty {
    padding: 6px 8px;
    font-size: var(--text-2xs);
    color: var(--text-muted);
  }
  .user-avatar {
    position: relative;
    flex-shrink: 0;
  }
  .user-info {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .user-name {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .user-id {
    font-size: var(--text-2xs);
    color: var(--text-muted);
    font-family: var(--font-mono);
  }

  .sync-slot {
    min-width: 0;
  }
  .sync-slot :global(.offline-sync) {
    margin: 4px 14px 6px;
  }

  @media (max-width: 768px) {
    .dock-slot {
      display: none;
    }
    .sidebar {
      flex: 1;
      width: 100%;
      min-height: 0;
      padding-right: var(--safe-right);
      background: var(--bg-secondary);
      backdrop-filter: none;
      -webkit-backdrop-filter: none;
      box-shadow: none;
    }
    .user-panel {
      padding-bottom: var(--safe-bottom);
    }
    .sidebar-header {
      border-bottom-color: color-mix(
        in srgb,
        var(--border) calc(var(--collapse, 0) * 100%),
        transparent
      );
    }
    .brand {
      opacity: var(--collapse, 0);
    }
    .sidebar:not(.collapsed) .brand {
      visibility: hidden;
    }
    .contacts-list {
      overscroll-behavior-y: none;
    }
    .large-title {
      display: block;
      padding: 2px 6px 10px;
      font-size: 30px;
      font-weight: 800;
      letter-spacing: -0.03em;
      line-height: 1.1;
      transform-origin: left bottom;
      opacity: calc(1 - var(--collapse, 0));
      scale: calc(1 - var(--collapse, 0) * 0.12);
    }
    .contacts-list .search-trigger {
      width: 100%;
      margin: 0 0 10px;
    }
  }

  @media (max-width: 960px) and (min-width: 769px) {
    .sidebar {
      width: 240px;
    }
  }

  .archived-header {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    padding: 10px 14px;
    margin-top: 6px;
    border-top: 1px solid var(--border-light);
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-weight: 600;
    transition: color var(--transition);
  }
  @media (hover: hover) {
    .archived-header:hover {
      color: var(--text-secondary);
    }
  }
</style>
