<script lang="ts">
  import { goto, onNavigate } from '$app/navigation';
  import { log } from '#lib/utils/log.js';
  import { onMount } from 'svelte';
  import { page } from '$app/state';
  import { listenTo } from '#lib/api/events.js';
  import { contactsState } from '#lib/state/contacts.svelte.js';
  import { messagesState } from '#lib/state/messages.svelte.js';
  import { profileState } from '#lib/state/profile.svelte.js';
  import { networkState } from '#lib/state/network.svelte.js';
  import { pinnedConvosState } from '#lib/state/pinnedConvos.svelte.js';
  import Sidebar from '#lib/components/Sidebar.svelte';
  import PageCrash from '#lib/components/PageCrash.svelte';
  import AutostartPrompt from '#lib/components/AutostartPrompt.svelte';
  import WinstonTip from '#lib/components/WinstonTip.svelte';
  import CommandPalette from '#lib/components/CommandPalette.svelte';
  import ShortcutsHelp from '#lib/components/ShortcutsHelp.svelte';
  import CallOverlay from '#lib/components/CallOverlay.svelte';
  import CallIncoming from '#lib/components/CallIncoming.svelte';
  import CallPill from '#lib/components/CallPill.svelte';
  import { callState } from '#lib/state/call.svelte.js';
  import { setBadgeCount, setTrayUnread } from '#lib/api/window.js';
  import { viewport } from '#lib/state/viewport.svelte.js';
  import { overlays } from '#lib/state/overlays.svelte.js';
  import { stack, popTo } from '#lib/state/stack.svelte.js';
  import { swipe, type SwipeMove, type SwipeRelease } from '#lib/utils/gestures.js';
  import { isTyping } from '#lib/utils/isTyping.js';
  import { forgetContact } from '#lib/utils/contactActions.js';
  import { project } from '#lib/utils/motion.js';
  import * as haptics from '#lib/utils/haptics.js';
  import { routeTransition } from '#lib/utils/routeTransition.js';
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
        const fn = await listenTo('contact_removed', (p) => void forgetContact(p.contactId));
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
    if (next) goto('/chat/' + next.userId);
  }

  function onGlobalKey(e: KeyboardEvent) {
    const mod = e.metaKey || e.ctrlKey;
    if (callState.fullscreen) return;

    if (mod && !e.altKey && e.key.toLowerCase() === 'k') {
      if (e.shiftKey) return;
      e.preventDefault();
      if (commandOpen || !overlays.open) commandOpen = !commandOpen;
      return;
    }
    if (mod && e.key === '/') {
      e.preventDefault();
      if (helpOpen || !overlays.open) helpOpen = !helpOpen;
      return;
    }
    if (commandOpen || helpOpen || overlays.open) return;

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
        if (c) goto('/chat/' + c.userId);
      }
    }
  }

  $effect(() => {
    window.addEventListener('keydown', onGlobalKey);
    return () => window.removeEventListener('keydown', onGlobalKey);
  });

  onNavigate(routeTransition);

  // Compact screens stack every page over the conversation list, which is home.
  const pushed = $derived(page.url.pathname !== '/');
  const stackProgress = $derived(
    stack.leaving || !pushed ? 0 : stack.drag === null ? 1 : 1 - stack.drag
  );

  let contentEl = $state<HTMLElement | null>(null);

  function onBackMove({ dx }: SwipeMove) {
    const width = contentEl?.offsetWidth || window.innerWidth;
    stack.drag = Math.min(Math.max(dx / width, 0), 1);
  }

  function onBackEnd({ dx, vx }: SwipeRelease) {
    const width = contentEl?.offsetWidth || window.innerWidth;
    stack.drag = null;
    if (dx + project(vx) * 0.3 < width * 0.4 && vx < 0.5) return;
    void haptics.impact('light');
    void popTo('/');
  }
</script>

{#snippet offlineBanner()}
  <div class="offline-banner" role="status" data-tauri-drag-region>
    <span class="offline-dot"></span>
    <span>{t('layout.bannerOffline')}</span>
  </div>
{/snippet}

<div class={['shell', { dragging: stack.drag !== null }]} style:--stack={stackProgress}>
  <div class={['home-pane', { offline: isOffline }]} inert={viewport.compact && pushed}>
    {#if isOffline && viewport.compact}
      {@render offlineBanner()}
    {/if}
    <Sidebar contacts={sortedContacts} {currentChatId} onOpenCommand={() => (commandOpen = true)} />
  </div>

  <main
    class={['content', { offline: isOffline }]}
    inert={viewport.compact && !pushed}
    bind:this={contentEl}
    {@attach swipe(() => ({
      edge: 24,
      direction: 1,
      enabled: viewport.compact && pushed && !stack.leaving,
      canStart: () => !overlays.open,
      onMove: onBackMove,
      onEnd: onBackEnd,
    }))}
  >
    {#if isOffline}
      {@render offlineBanner()}
    {/if}
    <svelte:boundary onerror={(e) => log.error('Page crashed:', e)}>
      {@render children()}
      {#snippet failed(error, reset)}
        <PageCrash {error} {reset} />
      {/snippet}
    </svelte:boundary>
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
    background: var(--warning);
    color: var(--on-warning);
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
    background: var(--on-warning);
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

  .home-pane {
    display: contents;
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

  @media (min-width: 769px) {
    :global(html[data-vt='route']) .content {
      view-transition-name: page;
    }
  }

  @media (max-width: 768px) {
    .shell {
      position: relative;
    }
    .home-pane,
    .content {
      position: absolute;
      inset: 0;
      transition: transform var(--dur-slow) var(--ease-out);
    }
    .home-pane {
      display: flex;
      flex-direction: column;
      background: var(--bg-secondary);
      transform: translateX(calc(var(--stack) * -28%));
    }
    .home-pane::after {
      content: '';
      position: absolute;
      inset: 0;
      background: #000;
      opacity: calc(var(--stack) * 0.4);
      pointer-events: none;
      transition: opacity var(--dur-slow) var(--ease-out);
    }
    .content {
      width: 100%;
      background: var(--bg-primary);
      transform: translateX(calc((1 - var(--stack)) * 100%));
      box-shadow: -12px 0 32px rgba(0, 0, 0, calc(var(--stack) * 0.35));
    }
    .shell.dragging .home-pane,
    .shell.dragging .home-pane::after,
    .shell.dragging .content {
      transition: none;
    }

    .home-pane.offline,
    .content.offline {
      padding-top: 30px;
    }
    .offline-banner {
      top: 0;
      padding-top: calc(6px + var(--safe-top));
    }
  }
</style>
