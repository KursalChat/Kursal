<script lang="ts">
  import { ChevronLeft, ShieldAlert, Search, Radio, Phone } from '@lucide/svelte';
  import Avatar from '#lib/components/Avatar.svelte';
  import IconButton from '#lib/components/IconButton.svelte';
  import OfflineSyncIndicator from '#lib/components/OfflineSyncIndicator.svelte';
  import { contactsState } from '#lib/state/contacts.svelte.js';
  import { callState } from '#lib/state/call.svelte.js';
  import { navigateUp } from '#lib/state/overlays.svelte.js';
  import type { ContactResponse } from '#lib/types.js';
  import { t } from '#lib/i18n/index.js';
  import { connectionLabel } from '#lib/utils/connectionLabel.js';
  import { viewport } from '#lib/state/viewport.svelte.js';

  interface Props {
    contact: ContactResponse;
    onOpenProfile: () => void;
    onOpenSecurity: () => void;
    onOpenConnection: () => void;
    onSearch: () => void;
  }

  let { contact, onOpenProfile, onOpenSecurity, onOpenConnection, onSearch }: Props = $props();

  const status = $derived(contactsState.connectionStatus[contact.userId] ?? 'disconnected');

  const statusLabel = $derived(connectionLabel(status, contactsState.lastSeenAt(contact.userId)));
  // Phones keep only the call button here. The rest lives in the profile sheet.
  const compact = $derived(viewport.compact);
</script>

<header class="chat-header" data-tauri-drag-region="deep">
  <div class="header-left">
    <button class="menu-btn" onclick={navigateUp} aria-label={t('common.back')}>
      <ChevronLeft size={22} />
    </button>
    <button
      class="header-profile"
      onclick={onOpenProfile}
      aria-label={
        compact && !contact.verified
          ? t('chat.header.viewProfileUnverified')
          : t('chat.header.viewProfile')
      }
    >
      <span class="header-avatar">
        <Avatar name={contact.displayName} src={contact.avatarPath} size={34} {status} showStatus />
        {#if compact && !contact.verified}
          <span class="unverified-badge" aria-hidden="true"><ShieldAlert size={10} /></span>
        {/if}
      </span>
      <div class="header-info">
        <div class="header-name-row">
          <span class="header-name">{contact.displayName}</span>
          {#if
            contactsState.aliasFor(contact.userId) &&
            contact.profileName &&
            contact.profileName !== contact.displayName
          }
            <span class="header-real-name">~ {contact.profileName}</span>
          {/if}
        </div>
        <span class="header-meta">
          <span class="header-status" data-status={status}>{statusLabel}</span>
          <span class="header-sync"><OfflineSyncIndicator compact /></span>
        </span>
      </div>
    </button>
  </div>
  <div class="header-right">
    <IconButton
      icon={Phone}
      label={t('chat.call.startCall')}
      size={17}
      box={36}
      onclick={() => callState.start(contact.userId)}
      disabled={callState.status !== 'idle'}
    />
    {#if !compact}
      <IconButton
        icon={Search}
        label={t('chat.header.search')}
        size={17}
        box={36}
        onclick={onSearch}
      />
      <IconButton
        icon={Radio}
        label={t('chat.header.connectionInfo')}
        size={17}
        box={36}
        onclick={onOpenConnection}
      />
    {/if}
    {#if !contact.verified && !compact}
      <button
        class="verify-btn"
        title={t('chat.header.verifyIdentity')}
        onclick={onOpenSecurity}
        aria-label={t('chat.header.verifyIdentity')}
      >
        <ShieldAlert size={16} />
      </button>
    {/if}
  </div>
</header>

<style>
  .chat-header {
    height: calc(var(--header-height) + var(--safe-top));
    padding: var(--safe-top) max(12px, var(--safe-right)) 0 max(12px, var(--safe-left));
    display: flex;
    align-items: center;
    justify-content: space-between;
    border-bottom: 1px solid var(--border);
    background: var(--surface);
    backdrop-filter: blur(16px);
    -webkit-backdrop-filter: blur(16px);
    flex-shrink: 0;
    z-index: 10;
  }
  .header-left {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .menu-btn {
    display: none;
    width: 36px;
    height: 36px;
    align-items: center;
    justify-content: center;
    border-radius: var(--radius-md);
    color: var(--text-secondary);
    transition: background var(--transition);
    -webkit-app-region: no-drag;
  }
  @media (hover: hover) {
    .menu-btn:hover {
      background: var(--bg-hover);
      color: var(--text-primary);
    }
  }
  .menu-btn:active {
    background: var(--bg-hover);
    transform: scale(0.96);
  }
  @media (max-width: 768px) {
    .menu-btn {
      display: flex;
    }
    .header-left {
      flex: 1;
    }
    .header-profile {
      max-width: 100%;
    }
    :global(html.mac) .chat-header {
      padding-left: 78px;
    }
  }

  .header-profile {
    display: inline-flex;
    align-items: center;
    gap: 12px;
    padding: 4px 10px 4px 6px;
    border-radius: var(--radius-md);
    transition: background var(--transition);
    min-width: 0;
    max-width: min(320px, 60vw);
    -webkit-app-region: no-drag;
  }
  .header-avatar {
    position: relative;
    display: flex;
    flex-shrink: 0;
  }
  .unverified-badge {
    position: absolute;
    top: -3px;
    right: -4px;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    background: var(--warning);
    color: var(--on-warning);
    box-shadow: 0 0 0 2px var(--bg-secondary);
  }
  @media (hover: hover) {
    .header-profile:hover {
      background: var(--bg-hover);
    }
  }
  .header-info {
    display: flex;
    flex-direction: column;
    min-width: 0;
    align-items: flex-start;
    gap: 1px;
  }
  .header-name-row {
    display: flex;
    align-items: baseline;
    gap: 6px;
    min-width: 0;
    max-width: 100%;
  }
  .header-name {
    font-size: 14.5px;
    font-weight: 600;
    line-height: 1.2;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .header-real-name {
    font-size: 11.5px;
    color: var(--text-muted);
    font-family: var(--font-mono);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    flex-shrink: 1;
    min-width: 0;
  }
  .header-meta {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  /* Desktop reads this off the sidebar footer; the header only carries it on
     mobile, where the sidebar is a closed slide-over. */
  .header-sync {
    display: none;
  }
  @media (max-width: 768px) {
    .header-sync {
      display: inline-flex;
    }
  }
  .header-status {
    font-size: var(--text-xs);
    color: var(--text-muted);
    line-height: 1.2;
    transition: color var(--transition);
  }
  .header-status[data-status='direct'],
  .header-status[data-status='holepunch'] {
    color: var(--success);
  }
  .header-status[data-status='relay'] {
    color: var(--info);
  }
  .header-status[data-status='connecting'] {
    color: var(--warning);
  }
  .header-right {
    display: flex;
    gap: 4px;
    -webkit-app-region: no-drag;
  }
  .verify-btn {
    width: 36px;
    height: 36px;
    border-radius: var(--radius-md);
    background: rgba(251, 191, 36, 0.12);
    color: var(--warning);
    display: flex;
    align-items: center;
    justify-content: center;
    transition: background var(--transition);
  }
  @media (hover: hover) {
    .verify-btn:hover {
      background: rgba(251, 191, 36, 0.22);
    }
  }
  .verify-btn:active {
    transform: scale(0.95);
  }
</style>
