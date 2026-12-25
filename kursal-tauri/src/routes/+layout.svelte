<script lang="ts">
  import '../app.css';
  import { log } from '#lib/utils/log.js';
  import { onMount, untrack } from 'svelte';
  import { page } from '$app/state';
  import { listenTo } from '#lib/api/events.js';
  import { onAction } from '@tauri-apps/plugin-notification';
  import { onOpenUrl } from '@tauri-apps/plugin-deep-link';
  import { goto } from '$app/navigation';
  import { contactsState } from '#lib/state/contacts.svelte.js';
  import { messagesState } from '#lib/state/messages.svelte.js';
  import { draftsState } from '#lib/state/drafts.svelte.js';
  import { pinnedConvosState } from '#lib/state/pinnedConvos.svelte.js';
  import { archivedConvosState } from '#lib/state/archivedConvos.svelte.js';
  import { trustedDomainsState } from '#lib/state/trustedDomains.svelte.js';
  import { notifications } from '#lib/state/notifications.svelte.js';
  import { t } from '#lib/i18n/index.js';
  import { appearanceState } from '#lib/state/appearance.svelte.js';
  import { prefsState } from '#lib/state/prefs.svelte.js';
  import { settingsState } from '#lib/state/settings.svelte.js';
  import {
    notifyMessage,
    getPermission,
    isInDndWindow,
    getNotificationContact,
    clearNotificationsFor,
  } from '#lib/state/systemNotify.svelte.js';
  import { getNetworkStatus } from '#lib/api/settings.js';
  import { frontendReady } from '#lib/api/identity.js';
  import { OS, isMobile, focusMainWindow } from '#lib/api/window.js';
  import { notifyError } from '#lib/utils/errors.js';
  import { notifyContactAdded } from '#lib/utils/contactActions.js';
  import { ltcImportErrorText } from '#lib/utils/ltcErrors.js';
  import { decodeLtcPayload } from '#lib/utils/ltcLink.js';
  import { importLtc } from '#lib/api/ltc.js';
  import { registerCoreListeners } from '#lib/state/eventBus.js';
  import { trackViewport, blockPinchZoom } from '#lib/utils/viewport.js';
  import { isTyping } from '#lib/utils/isTyping.js';
  import { readRaw, writeRaw, readJson } from '#lib/utils/storage.js';
  import { APP_LOCK_KEY } from '#lib/utils/storage-keys.js';
  import { runStartupDialogs } from '#lib/api/dialogs.js';
  import { handleBackendDialog } from '#lib/state/dialogBridge.svelte.js';
  import { noticesReady } from '#lib/api/notices.js';
  import { showNotice } from '#lib/state/notices.js';
  import { startupState } from '#lib/state/startup.svelte.js';
  import StartupScreen from '#lib/components/StartupScreen.svelte';
  import ToastContainer from '#lib/components/ToastContainer.svelte';
  import UpdateDownloadRing from '#lib/components/UpdateDownloadRing.svelte';
  import ConfirmDialog from '#lib/components/ConfirmDialog.svelte';
  import { confirmDialog, confirmDialogWithCheckbox } from '#lib/state/confirm.svelte.js';
  import { callState } from '#lib/state/call.svelte.js';
  import {
    setBusyState,
    closeToBackground,
    closeForceQuit,
    setBackgroundMode,
    setCloseExplainerPending,
  } from '#lib/api/settings.js';
  import BiometricLock from '#lib/components/BiometricLock.svelte';
  import ShareTargetModal from '#lib/components/ShareTargetModal.svelte';
  import { shareIntentState } from '#lib/state/shareIntent.svelte.js';
  import CloseExplainer from '#lib/components/CloseExplainer.svelte';
  import type { CloseRequestedPayload } from '#lib/types.js';
  import { networkState } from '#lib/state/network.svelte.js';
  import { nearbyState } from '#lib/state/nearby.svelte.js';
  import { appFocusState } from '#lib/state/appFocus.svelte.js';
  import { initAndroidInsets } from '#lib/utils/android-insets.js';
  import { moveAppToBack, setKeepConnectedStrings } from '#lib/api/androidBackground.js';
  import { onBackButtonPress } from '@tauri-apps/api/app';
  import { handleBack } from '#lib/state/overlays.svelte.js';
  import { setCallChannelStrings } from '#lib/api/androidCalls.js';

  initAndroidInsets();

  let { children } = $props();
  let backgroundUnread = 0;
  let baseTitle = 'Kursal';

  async function handleAddNodeLink(payload: string) {
    let addr = payload;
    try {
      addr = decodeURIComponent(payload);
    } catch {
      addr = payload;
    }

    addr = addr.trim();
    if (!addr) return;
    const ok = await confirmDialog({
      title: t('settings.network.addNodeConfirmTitle'),
      message: t('settings.network.addNodeConfirmMessage', { addr }),
      confirmLabel: t('settings.network.addNodeConfirmYes'),
    });
    if (!ok) return;
    try {
      await settingsState.addNode(addr);
    } catch (e) {
      notifyError(e);
    }
  }

  async function handleLtcLink(payload: string) {
    const confirmed = await confirmDialog({
      title: t('addContact.methodSelection.deepLinkConfirmTitle'),
      message: t('addContact.methodSelection.deepLinkConfirmMessage'),
      confirmLabel: t('addContact.methodSelection.deepLinkConfirmButton'),
    });
    if (!confirmed) return;

    try {
      const contact = await importLtc(decodeLtcPayload(payload));
      contactsState.upsert(contact);
      // The lookup can take a while, so don't pull anyone out of a chat or a field.
      if (page.url.pathname.startsWith('/chat/') || isTyping()) notifyContactAdded(contact);
      else await goto(`/chat/${contact.userId}`);
    } catch (e) {
      log.error('Import from link failed:', e);
      notifications.push(ltcImportErrorText(e), 'error');
    }
  }

  // File pickers and permission prompts hide the app for a while too.
  const RELOCK_AFTER_MS = 60_000;
  const appLockOn = () => isMobile && readJson(APP_LOCK_KEY, false);
  const startsLocked = appLockOn();
  let unlocked = $state(!startsLocked);
  // Pages stay mounted under a later lock, so nothing in progress is lost.
  let opened = $state(!startsLocked);
  let relockDue = $state(false);
  let hiddenAt = 0;
  let heldLinks: (() => void)[] = [];

  $effect(() => appFocusState.setLocked(!unlocked));

  function unlock() {
    unlocked = true;
    opened = true;
    const due = heldLinks;
    heldLinks = [];
    for (const run of due) run();
  }

  function whenUnlocked(run: () => void) {
    if (unlocked) run();
    else heldLinks.push(run);
  }

  // A call keeps the app open, and the lock comes back once it ends.
  $effect(() => {
    if (!relockDue || callState.status !== 'idle') return;
    relockDue = false;
    unlocked = false;
  });

  // Registered before the first drain so a payload that finishes staging mid
  // startup still reaches us.
  const stopShareBridge = shareIntentState.listenForNative();

  // Shares staged by the OS are drained once the app is usable, so a locked
  // app keeps the payload on disk instead of dropping it.
  function drainShares() {
    if (startupState.ready && unlocked && !relockDue) void shareIntentState.drain();
  }
  $effect(drainShares);

  function handleSharePick(contactId: string) {
    shareIntentState.assign(contactId);
    void goto(`/chat/${contactId}`);
  }

  function refreshTitle() {
    document.title = backgroundUnread > 0 ? `(${backgroundUnread}) ${baseTitle}` : baseTitle;
  }

  $effect(() => {
    if (appFocusState.focused && backgroundUnread > 0) {
      backgroundUnread = 0;
      refreshTitle();
    }
  });

  // OS banner only when the window is unfocused; focused app gets an in-app
  // toast instead, and nothing at all while the sender's chat is open.
  function notifyIncoming(contactId: string, senderName: string, body: string) {
    const background = !appFocusState.focused;
    if (background) {
      backgroundUnread += 1;
      refreshTitle();
    }
    if (contactsState.isMuted(contactId)) return;
    if (background) {
      void notifyMessage({ contactId, senderName, body });
      return;
    }
    if (page.url.pathname === `/chat/${contactId}`) return;
    if (prefsState.notificationPreview === 'none' || isInDndWindow()) return;
    notifications.push(t('notifications.newMessageFrom', { sender: senderName }), 'info', {
      action: {
        label: t('notifications.openChat'),
        onClick: () => goto(`/chat/${contactId}`),
      },
    });
  }

  $effect(() => {
    if (!startupState.ready) return;
    const callActive = callState.status !== 'idle';
    const transferActive = messagesState.hasActiveTransfers;
    void setBusyState(callActive, transferActive).catch(() => {});
  });

  $effect(() => {
    setKeepConnectedStrings({
      title: t('notifications.keepConnectedTitle'),
      text: t('notifications.keepConnectedText'),
      channelName: t('notifications.keepConnectedChannel'),
      channelDescription: t('notifications.keepConnectedChannelDescription'),
    });
    setCallChannelStrings({
      incomingName: t('notifications.callsIncomingChannel'),
      incomingDescription: t('notifications.callsIncomingChannelDescription'),
      ongoingName: t('notifications.callsOngoingChannel'),
      ongoingDescription: t('notifications.callsOngoingChannelDescription'),
    });
  });

  const CLOSE_EXPLAINER_KEY = 'kursal_close_explainer_seen';
  let closeExplainerOpen = $state(false);

  function closeExplainerSeen(): boolean {
    return readRaw(CLOSE_EXPLAINER_KEY) === 'done';
  }

  async function markCloseExplainerSeen() {
    writeRaw(CLOSE_EXPLAINER_KEY, 'done');
    await setCloseExplainerPending(false).catch(() => {});
  }

  async function keepRunningInTray() {
    closeExplainerOpen = false;
    await markCloseExplainerSeen();
    await closeToBackground(false);
  }

  async function quitInsteadOfTray() {
    closeExplainerOpen = false;
    await markCloseExplainerSeen();
    try {
      await setBackgroundMode(false);
    } catch (e) {
      log.error('Failed to disable background mode', e);
    }
    await closeForceQuit();
  }

  function cancelCloseExplainer() {
    closeExplainerOpen = false;
  }

  async function handleNotificationAction(id: number | undefined) {
    await focusMainWindow();
    const contactId = id === undefined ? undefined : getNotificationContact(id);
    if (!contactId) return;
    await clearNotificationsFor(contactId);
    await goto(`/chat/${contactId}`);
  }

  async function handleCloseRequest(payload: CloseRequestedPayload) {
    if (payload.callActive) {
      const ok = await confirmDialog({
        title: t('layout.closeCallTitle'),
        message: payload.transferActive
          ? t('layout.closeCallWithTransferMessage')
          : t('layout.closeCallMessage'),
        confirmLabel: t('layout.closeCallConfirm'),
        tone: 'danger',
      });
      if (!ok) return;
      await callState.end();
      await closeForceQuit();
      return;
    }

    if (payload.transferActive) {
      const { confirmed, checked } = await confirmDialogWithCheckbox({
        title: t('layout.closeTransferTitle'),
        message: t('layout.closeTransferMessage'),
        confirmLabel: t('layout.closeTransferConfirm'),
        tone: 'warning',
        checkbox: { label: t('layout.closeTransferKeepGoing'), defaultChecked: true },
      });
      if (!confirmed) return;
      if (checked) await closeToBackground(true);
      else await closeForceQuit();
      return;
    }

    if (payload.firstClose) closeExplainerOpen = true;
  }

  onMount(() => {
    if (OS === 'macos') document.documentElement.classList.add('mac');
    appearanceState.init();
    const stopViewportTracking = trackViewport();
    const stopGestureBlock = blockPinchZoom();
    const stopStartup = startupState.init();

    const backButton =
      OS === 'android'
        ? onBackButtonPress(() => {
            const locked = startupState.ready && !unlocked;
            if (locked || !handleBack()) moveAppToBack();
          })
        : null;

    return () => {
      stopShareBridge();
      stopViewportTracking();
      stopGestureBlock();
      stopStartup();
      void backButton?.then((listener) => listener.unregister());
    };
  });

  // Everything in here needs the core. Asked too early, stores read as empty and save that.
  $effect(() => {
    if (startupState.ready) return untrack(startApp);
  });

  function startApp() {
    prefsState.init();
    void settingsState.load();
    void draftsState.init();
    void pinnedConvosState.init();
    void archivedConvosState.init();
    void trustedDomainsState.init();
    void getPermission();

    if (!isMobile) void setCloseExplainerPending(!closeExplainerSeen()).catch(() => {});
    const unlistenPromises: Array<Promise<() => void>> = [];
    baseTitle = document.title || 'Kursal';

    const notificationActionReady = onAction((event) => {
      void handleNotificationAction(event.notification?.id).catch((err) => {
        log.error('Failed to handle notification action:', err);
      });
    });
    unlistenPromises.push(
      notificationActionReady.then((listener) => () => {
        void listener.unregister().catch((err) => {
          log.error('Failed to unregister notification action listener:', err);
        });
      })
    );

    const backendDialogReady = listenTo('backend_dialog', (p) => {
      void handleBackendDialog(p);
    });
    unlistenPromises.push(backendDialogReady);
    void backendDialogReady.then(() => runStartupDialogs());

    // The iOS share extension foregrounds the app with kursal://share.
    unlistenPromises.push(onOpenUrl(drainShares));

    // Desktop "Open with Kursal" hands the files straight to the backend.
    unlistenPromises.push(listenTo('share_received', drainShares));

    const stopFocusTracking = appFocusState.init();

    const handleVisibilityChange = () => {
      if (document.hidden) {
        hiddenAt = Date.now();
        void draftsState.flush().catch(() => {});
      } else {
        if (appLockOn() && Date.now() - hiddenAt >= RELOCK_AFTER_MS) relockDue = true;
        drainShares();
      }
    };
    document.addEventListener('visibilitychange', handleVisibilityChange);

    let closeConfirmOpen = false;
    unlistenPromises.push(
      listenTo('close_requested', async (p) => {
        if (closeConfirmOpen) return;
        closeConfirmOpen = true;
        try {
          await handleCloseRequest(p);
        } finally {
          closeConfirmOpen = false;
        }
      })
    );

    const noticeReady = listenTo('notice', (notice) => {
      whenUnlocked(() => void showNotice(notice));
    });
    unlistenPromises.push(noticeReady);
    void noticeReady.then(() => noticesReady());

    void contactsState.load();
    void messagesState.hydrate();

    // Seed from a direct query: the network_online event only fires on
    // changes, so a webview (re)load would otherwise show stale defaults.
    void getNetworkStatus()
      .then((s) => networkState.set(s.peerCount > 0, s.peerCount))
      .catch(() => {});

    // frontend_ready replays cold-start deep links as backend_signal, so the
    // listener must be live before we call it or the first emit is missed.
    const backendSignalReady = listenTo('backend_signal', (event) => {
      const signal = event.signal;
      const payload = event.payload;

      if (signal == 'open_settings') {
        whenUnlocked(() => goto('/settings'));
      } else if (signal == 'new_contact') {
        whenUnlocked(() => goto('/add-contact'));
      } else if (signal == 'open_otp') {
        whenUnlocked(() => goto(`/add-contact?receive=${encodeURIComponent(payload)}`));
      } else if (signal == 'open_ltc') {
        whenUnlocked(() => void handleLtcLink(payload));
      } else if (signal == 'add_node') {
        whenUnlocked(() => void handleAddNodeLink(payload));
      } else if (signal == 'handle_incoming_error') {
        log.warn('Failed to process an incoming message', payload);
      }
    });
    unlistenPromises.push(backendSignalReady);
    void backendSignalReady.then(() => frontendReady());

    const stopCoreListeners = registerCoreListeners({
      notifyIncoming,
      onContactAdded: (contact) => {
        const verify = contact.viaNearby && !contact.verified;
        const path = `/chat/${contact.userId}${verify ? '?verify=1' : ''}`;
        // Anyone holding a contact card can trigger this at any time, so it only
        // moves someone who is adding a contact right now. Leaving drops open requests.
        const canLeave = !isTyping() && !nearbyState.hasOtherRequest(contact.peerId);
        if (page.url.pathname === '/add-contact' && canLeave) void goto(path);
        else notifyContactAdded(contact, path);
      },
    });

    return () => {
      document.removeEventListener('visibilitychange', handleVisibilityChange);
      stopFocusTracking();
      stopCoreListeners();
      backgroundUnread = 0;
      refreshTitle();
      void Promise.all(unlistenPromises).then((fns) => {
        fns.forEach((fn) => fn());
      });
    };
  }
</script>

{#if !startupState.ready}
  <StartupScreen />
{:else}
  {#if opened}
    <div class="pages" inert={!unlocked}>
      {@render children()}
    </div>
  {/if}
  {#if !unlocked}
    <BiometricLock onUnlock={unlock} />
  {/if}
{/if}
{#if unlocked && shareIntentState.awaitingTarget && shareIntentState.head}
  <ShareTargetModal
    payload={shareIntentState.head}
    onPick={handleSharePick}
    onCancel={() => void shareIntentState.discardHead()}
  />
{/if}
{#if unlocked || !startupState.ready}
  <ToastContainer />
  <ConfirmDialog />
{/if}
<UpdateDownloadRing />
<CloseExplainer
  open={closeExplainerOpen}
  onKeep={() => void keepRunningInTray()}
  onOptOut={() => void quitInsteadOfTray()}
  onCancel={cancelCloseExplainer}
/>

<style>
  .pages {
    display: contents;
  }
</style>
