<script lang="ts">
  import { goto } from '$app/navigation';
  import { log } from '#lib/utils/log.js';
  import { onMount } from 'svelte';
  import { page } from '$app/state';
  import { listen } from '@tauri-apps/api/event';
  import { Menu } from '@lucide/svelte';
  import { contactsState } from '#lib/state/contacts.svelte.js';
  import { messagesState } from '#lib/state/messages.svelte.js';
  import { profileState } from '#lib/state/profile.svelte.js';
  import { networkState } from '#lib/state/network.svelte.js';
  import { pinnedConvosState } from '#lib/state/pinnedConvos.svelte.js';
  import Sidebar from '#lib/components/Sidebar.svelte';
  import AutostartPrompt from '#lib/components/AutostartPrompt.svelte';
  import WinstonTip from '#lib/components/WinstonTip.svelte';
  import CommandPalette from '#lib/components/CommandPalette.svelte';
  import ShortcutsHelp from '#lib/components/ShortcutsHelp.svelte';
  import CallOverlay from '#lib/components/CallOverlay.svelte';
  import CallIncoming from '#lib/components/CallIncoming.svelte';
  import CallPill from '#lib/components/CallPill.svelte';
  import { callState } from '#lib/state/call.svelte.js';
  import { setBadgeCount, setTrayUnread } from '#lib/api/window.js';
  import { uiState } from '#lib/state/ui.svelte.js';
  import type { ContactRemovedPayload } from '#lib/types.js';
  import { t, dateLocale } from '#lib/i18n/index.js';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { confirmDialog } from '#lib/state/confirm.svelte.js';
  import { acceptTerms, termsDateLabel, termsPending, TERMS_URL } from '#lib/utils/terms.js';

  let { children } = $props();

  const totalUnread = $derived(messagesState.totalUnread());

  const isOffline = $derived(networkState.initialized && !networkState.online);

  $effect(() => {
    const count = totalUnread;
    (async () => {
      await setBadgeCount(count);
      await setTrayUnread(count);
    })();
  });

  async function promptTermsIfChanged() {
    if (!termsPending()) return;
    const accepted = await confirmDialog({
      title: t('terms.updatedTitle'),
      message: t('terms.updatedMessage', { date: termsDateLabel(dateLocale()) }),
      detail: t('terms.updatedDetail'),
      confirmLabel: t('terms.acceptButton'),
      cancelLabel: t('terms.laterButton'),
      dismissible: false,
      link: {
        label: t('terms.reviewButton'),
        onClick: () => {
          openUrl(TERMS_URL).catch((e) => log.error('Failed to open terms', e));
        },
      },
    });
    if (accepted) acceptTerms();
  }

  onMount(() => {
    void callState.init();
    void promptTermsIfChanged();
    let unlisten: (() => void) | null = null;
    let disposed = false;
    (async () => {
      await profileState.load();

      try {
        const fn = await listen<ContactRemovedPayload>('contact_removed', (e) => {
          const removedId = e.payload.contactId;
          contactsState.remove(removedId);
          if (currentChatId === removedId) {
            goto('/', { replaceState: true });
          }
        });
        if (disposed) fn();
        else unlisten = fn;
      } catch (e) {
        log.error('Failed to set up listeners:', e);
      }
    })();
    return () => {
      disposed = true;
      unlisten?.();
    };
  });

  const currentChatId = $derived(page.params.id);

  const sortedContacts = $derived.by(() => {
    const list = [...contactsState.contacts];
    list.sort((a, b) => {
      const ap = pinnedConvosState.has(a.userId) ? 1 : 0;
      const bp = pinnedConvosState.has(b.userId) ? 1 : 0;
      if (ap !== bp) return bp - ap;
      return contactsState.activityAt(b) - contactsState.activityAt(a);
    });
    return list;
  });

  let commandOpen = $state(false);
  let helpOpen = $state(false);

  function switchConversation(dir: number, unreadOnly: boolean) {
    let list = sortedContacts;
    if (unreadOnly) list = list.filter((c) => messagesState.unreadFor(c.userId) > 0);
    if (list.length === 0) return;
    const idx = list.findIndex((c) => c.userId === currentChatId);
    const nextIdx =
      idx === -1 ? (dir > 0 ? 0 : list.length - 1) : (idx + dir + list.length) % list.length;
    const next = list[nextIdx];
    if (next) {
      uiState.mobileSidebarOpen = false;
      goto('/chat/' + next.userId);
    }
  }

  function isTyping() {
    const el = document.activeElement;
    return (
      el instanceof HTMLInputElement ||
      el instanceof HTMLTextAreaElement ||
      (el instanceof HTMLElement && el.isContentEditable)
    );
  }

  function onGlobalKey(e: KeyboardEvent) {
    const mod = e.metaKey || e.ctrlKey;

    if (mod && !e.altKey && e.key.toLowerCase() === 'k') {
      if (e.shiftKey) return;
      e.preventDefault();
      commandOpen = !commandOpen;
      return;
    }
    if (mod && e.key === '/') {
      e.preventDefault();
      helpOpen = !helpOpen;
      return;
    }
    if (commandOpen || helpOpen) return;

    // Option+digit types { [ ] } | on German and French layouts, so the jump-to-
    // conversation shortcut has to stay out of focused text fields.
    if (e.altKey && !mod) {
      if (e.key === 'ArrowDown') {
        e.preventDefault();
        switchConversation(1, e.shiftKey);
      } else if (e.key === 'ArrowUp') {
        e.preventDefault();
        switchConversation(-1, e.shiftKey);
      } else if (!e.shiftKey && !isTyping() && /^Digit[1-9]$/.test(e.code)) {
        e.preventDefault();
        const c = sortedContacts[Number(e.code.slice(5)) - 1];
        if (c) {
          uiState.mobileSidebarOpen = false;
          goto('/chat/' + c.userId);
        }
      }
    }
  }

  $effect(() => {
    window.addEventListener('keydown', onGlobalKey);
    return () => window.removeEventListener('keydown', onGlobalKey);
  });
</script>

<div class="shell" class:chat-active={!!currentChatId}>
  <div
    class="backdrop"
    class:shown={uiState.mobileSidebarOpen}
    style={uiState.sidebarDrag !== null ? `opacity: ${uiState.sidebarDrag}; transition: none;` : ''}
    onclick={() => (uiState.mobileSidebarOpen = false)}
    aria-hidden="true"
  ></div>

  <div class="mobile-bar" class:hidden={!!currentChatId} data-tauri-drag-region="deep">
    <button
      class="mobile-menu"
      onclick={() => (uiState.mobileSidebarOpen = true)}
      aria-label={t('layout.openMenu')}
      data-tour="mobile-menu"
    >
      <Menu size={22} />
    </button>
    <button class="mobile-title" onclick={() => goto('/')}>
      {t('layout.appName')}<span class="prompt">:~$</span>
    </button>
  </div>

  <Sidebar contacts={sortedContacts} {currentChatId} onOpenCommand={() => (commandOpen = true)} />

  <main class="content" class:offline={isOffline}>
    {#if isOffline}
      <div class="offline-banner" role="status" data-tauri-drag-region>
        <span class="offline-dot"></span>
        <span>{t('layout.bannerOffline')}</span>
      </div>
    {/if}
    {@render children()}
  </main>
</div>

<WinstonTip />
<AutostartPrompt />
<CommandPalette bind:open={commandOpen} onClose={() => (commandOpen = false)} />
<ShortcutsHelp bind:open={helpOpen} onClose={() => (helpOpen = false)} />
<CallOverlay />
<CallIncoming />
<CallPill />

<style>
  .shell {
    display: flex;
    height: 100%;
    overflow: hidden;
  }

  .offline-banner {
    position: absolute;
    top: var(--safe-top);
    left: 0;
    right: 0;
    z-index: 50;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 6px max(12px, var(--safe-right)) 6px max(12px, var(--safe-left));
    background: var(--warning, #f59e0b);
    color: #1a1300;
    font-size: 12.5px;
    font-weight: 600;
    box-shadow: 0 1px 4px rgba(0, 0, 0, 0.18);
    user-select: none;
    cursor: default;
    animation: offline-banner-in 220ms ease;
  }
  .offline-banner > * {
    pointer-events: none;
  }
  .offline-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: #1a1300;
    animation: offline-dot-pulse 1.6s ease-in-out infinite;
  }
  @keyframes offline-banner-in {
    from {
      transform: translateY(-100%);
      opacity: 0;
    }
    to {
      transform: translateY(0);
      opacity: 1;
    }
  }
  @keyframes offline-dot-pulse {
    0%,
    100% {
      opacity: 1;
    }
    50% {
      opacity: 0.4;
    }
  }

  .backdrop {
    display: none;
  }
  .mobile-bar {
    display: none;
  }

  .mobile-bar :global(button),
  .mobile-title {
    -webkit-app-region: no-drag;
  }

  .prompt {
    color: var(--accent);
    font-weight: 600;
    font-family: var(--font-mono);
  }

  .content {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    background: transparent;
    position: relative;
    z-index: 1;
  }
  /* Offline banner is absolutely positioned at the top; reserve space so it
   * never overlaps the page header beneath it. ~30px banner body. */
  .content.offline {
    padding-top: calc(30px + var(--safe-top));
  }

  @media (max-width: 768px) {
    .backdrop {
      display: block;
      position: fixed;
      inset: 0;
      background: rgba(0, 0, 0, 0.6);
      z-index: 50;
      opacity: 0;
      pointer-events: none;
      transition: opacity 0.2s ease;
    }
    .backdrop.shown {
      opacity: 1;
      pointer-events: auto;
    }

    .mobile-bar {
      display: flex;
      align-items: center;
      gap: 8px;
      position: fixed;
      top: 0;
      left: 0;
      right: 0;
      height: calc(var(--header-height) + var(--safe-top));
      padding: var(--safe-top) max(6px, var(--safe-right)) 0 max(6px, var(--safe-left));
      background: var(--panel);
      backdrop-filter: blur(20px) saturate(140%);
      -webkit-backdrop-filter: blur(20px) saturate(140%);
      border-bottom: 1px solid var(--border);
      z-index: 30;
    }
    .mobile-bar.hidden {
      display: none;
    }
    :global(html.mac) .mobile-bar {
      padding-left: 78px;
    }
    .mobile-menu {
      width: 40px;
      height: 40px;
      display: flex;
      align-items: center;
      justify-content: center;
      color: var(--text-primary);
      border-radius: var(--radius-md);
    }
    .mobile-menu:active {
      background: var(--bg-hover);
    }
    .mobile-title {
      position: absolute;
      left: 50%;
      top: var(--safe-top);
      bottom: 0;
      transform: translateX(-50%);
      display: flex;
      align-items: center;
      padding: 0 10px;
      font-size: 16px;
      font-weight: 700;
    }

    .content {
      width: 100%;
    }
    .shell:not(.chat-active) .content {
      padding-top: calc(var(--header-height) + var(--safe-top));
    }
    .shell:not(.chat-active) .content.offline {
      padding-top: calc(var(--header-height) + 30px + var(--safe-top));
    }
    .shell.chat-active .content.offline {
      padding-top: 30px;
    }
    .shell.chat-active .offline-banner {
      top: 0;
      padding-top: calc(6px + var(--safe-top));
    }
    .shell:not(.chat-active) .offline-banner {
      top: calc(var(--header-height) + var(--safe-top));
    }
  }
</style>
