<script lang="ts" module>
  let openStrips = 0;
</script>

<script lang="ts">
  import { onMount, onDestroy } from 'svelte';
  import { fade, slide } from 'svelte/transition';
  import { cubicOut } from 'svelte/easing';
  import { flip } from 'svelte/animate';
  import { log } from '#lib/utils/log.js';
  import {
    startNearby,
    stopNearby,
    getNearbyPeers,
    connectNearby,
    acceptNearby,
    declineNearby,
  } from '#lib/api/nearby.js';
  import { ensurePermission } from '#lib/api/permissions.js';
  import { nearbyPeerKey, nearbyState } from '#lib/state/nearby.svelte.js';
  import { notifyError } from '#lib/utils/errors.js';
  import { settingsState } from '#lib/state/settings.svelte.js';
  import { OS, isMobile } from '#lib/api/window.js';
  import { t } from '#lib/i18n/index.js';
  import type { NearbyOrigin } from '#lib/types.js';
  import { Bluetooth, Radar, Wifi } from '@lucide/svelte';

  const HINT_DELAY_MS = 15_000;

  let declining = $state<Set<string>>(new Set());
  let bluetoothDenied = $state(false);
  let foundNobody = $state(false);
  let pollInterval: ReturnType<typeof setInterval> | null = null;
  // Starting takes a permission prompt and a slow core call, and the page can
  // close during either. Discovery must not stay on after it.
  let destroyed = false;

  const mdnsDisabled = $derived(settingsState.loaded && !settingsState.nearbyShare);
  const requests = $derived(Object.entries(nearbyState.pendingRequests));
  const total = $derived(nearbyState.peers.length + requests.length);
  const searching = $derived(nearbyState.active && total === 0);

  $effect(() => {
    if (!searching) return;
    const timer = setTimeout(() => (foundNobody = true), HINT_DELAY_MS);
    return () => {
      clearTimeout(timer);
      foundNobody = false;
    };
  });

  function nobodyFoundHint(): string {
    if (isMobile) return t('addContact.nearby.nobodyFoundMobile');
    if (OS === 'macos') return t('addContact.nearby.nobodyFoundMac');
    if (OS === 'windows') return t('addContact.nearby.nobodyFoundWindows');
    return t('addContact.nearby.nobodyFoundOther');
  }

  function setBusy(set: Set<string>, peerId: string, isBusy: boolean) {
    const next = new Set(set);
    if (isBusy) next.add(peerId);
    else next.delete(peerId);
    return next;
  }

  openStrips++;

  onMount(async () => {
    try {
      await settingsState.load();
    } catch (e) {
      log.error('Settings load failed:', e);
    }
    if (destroyed) return;
    bluetoothDenied = !(await ensurePermission('bluetooth'));
    if (destroyed) return;
    try {
      const sessionName = await startNearby();
      if (destroyed) {
        await stop();
        return;
      }
      nearbyState.active = true;
      nearbyState.mySessionName = sessionName;
      await refreshPeers();
      if (!destroyed) pollInterval = setInterval(refreshPeers, 3000);
    } catch (e) {
      if (!destroyed) notifyError(e, 'addContact.nearby.discoveryFailed');
    }
  });

  onDestroy(() => {
    destroyed = true;
    openStrips--;
    if (pollInterval) clearInterval(pollInterval);
    void stop();
    nearbyState.reset();
  });

  async function refreshPeers() {
    try {
      const peers = await getNearbyPeers();
      if (!destroyed) nearbyState.setPeers(peers);
    } catch (e) {
      log.error('Failed to get nearby peers:', e);
    }
  }

  // A closed page can still get here after the next one started discovery.
  async function stop() {
    if (openStrips > 0) return;
    try {
      await stopNearby();
    } catch (e) {
      log.error('Stop nearby failed:', e);
    }
  }

  async function handleConnect(peerId: string, origin: NearbyOrigin) {
    nearbyState.setConnecting(peerId, true);
    try {
      await connectNearby(peerId, origin);
    } catch (e) {
      notifyError(e, 'addContact.nearby.connectionFailed');
    } finally {
      nearbyState.setConnecting(peerId, false);
    }
  }

  async function handleAccept(peerId: string) {
    nearbyState.setConnecting(peerId, true);
    try {
      await acceptNearby(peerId);
      nearbyState.removePendingRequest(peerId);
    } catch (e) {
      notifyError(e, 'addContact.nearby.acceptFailed');
    } finally {
      nearbyState.setConnecting(peerId, false);
    }
  }

  async function handleDecline(peerId: string) {
    declining = setBusy(declining, peerId, true);
    try {
      await declineNearby(peerId);
      nearbyState.removePendingRequest(peerId);
    } catch (e) {
      notifyError(e, 'addContact.nearby.declineFailed');
    } finally {
      declining = setBusy(declining, peerId, false);
    }
  }
</script>

<section class={['strip', { populated: total > 0 }]}>
  <div class="head">
    <Radar size={15} />
    <span class="label">{t('addContact.connect.rowNearby')}</span>
    <span class="who">
      {nearbyState.mySessionName
        ? t('addContact.nearby.yourName', { name: nearbyState.mySessionName })
        : t('addContact.nearby.startingDiscovery')}
    </span>
    <span class={['status', { live: nearbyState.active }]}>
      {#if nearbyState.active && total === 0}<span class="dot"></span>{/if}
      {total > 0 ? t('addContact.nearby.found', { count: total }) : t('addContact.nearby.scanning')}
    </span>
  </div>

  {#if mdnsDisabled}
    <p class="warn">{t('addContact.nearby.wifiDisabledDescription')}</p>
  {/if}

  {#if bluetoothDenied}
    <p class="warn">{t('addContact.nearby.bluetoothDeniedDescription')}</p>
  {/if}

  {#if foundNobody && !mdnsDisabled}
    <p class="hint" transition:slide={{ duration: 200, easing: cubicOut }}>{nobodyFoundHint()}</p>
  {/if}

  {#if total > 0}
    <div class="peers" transition:slide={{ duration: 200, easing: cubicOut }}>
      {#each requests as [peerId, sessionName] (peerId)}
        <div class="chip incoming" transition:fade={{ duration: 120 }}>
          <span class="chip-name">{sessionName}</span>
          <span class="chip-sub">{t('addContact.nearby.wantsToConnectShort')}</span>
          <button
            class="chip-action decline"
            type="button"
            disabled={nearbyState.connecting.has(peerId) || declining.has(peerId)}
            onclick={() => handleDecline(peerId)}
          >
            {t('addContact.nearby.declineButton')}
          </button>
          <button
            class="chip-action accept"
            type="button"
            disabled={nearbyState.connecting.has(peerId) || declining.has(peerId)}
            onclick={() => handleAccept(peerId)}
          >
            {t('addContact.nearby.acceptButton')}
          </button>
        </div>
      {/each}

      {#each nearbyState.peers as peer (nearbyPeerKey(peer))}
        <button
          class="chip peer"
          type="button"
          disabled={nearbyState.connecting.has(peer.peerId)}
          onclick={() => handleConnect(peer.peerId, peer.origin)}
          transition:fade={{ duration: 120 }}
          animate:flip={{ duration: 200 }}
        >
          {#if peer.origin === 'Bluetooth'}
            <Bluetooth size={12} strokeWidth={2.5} />
          {:else}
            <Wifi size={12} strokeWidth={2.5} />
          {/if}
          <span class="chip-name">{peer.sessionName}</span>
          <span class="chip-action accept">{t('addContact.nearby.connectButton')}</span>
        </button>
      {/each}
    </div>
  {/if}
</section>

<style>
  .strip {
    display: flex;
    flex-direction: column;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--bg-tertiary);
    padding: 10px 12px;
  }

  .strip.populated {
    border-color: color-mix(in srgb, var(--accent) 40%, transparent);
  }

  .head {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .head > :global(svg) {
    flex-shrink: 0;
    color: var(--accent);
  }

  .label {
    font-size: var(--text-sm);
    font-weight: 700;
    color: var(--text-primary);
    flex-shrink: 0;
  }

  .who {
    flex: 1;
    min-width: 0;
    font-size: var(--text-xs);
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .status {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
    font-size: var(--text-2xs);
    font-weight: 600;
    color: var(--text-muted);
  }

  .status.live {
    color: var(--text-secondary);
  }

  .dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--accent);
    animation: live-pulse 1.8s ease-out infinite;
  }

  @keyframes live-pulse {
    0% {
      box-shadow: 0 0 0 0 color-mix(in srgb, var(--accent) 55%, transparent);
    }
    70% {
      box-shadow: 0 0 0 5px color-mix(in srgb, var(--accent) 0%, transparent);
    }
    100% {
      box-shadow: 0 0 0 0 color-mix(in srgb, var(--accent) 0%, transparent);
    }
  }

  .warn {
    margin: 8px 0 0;
    font-size: var(--text-2xs);
    line-height: 1.45;
    color: var(--warning);
  }

  .hint {
    margin: 8px 0 0;
    font-size: var(--text-2xs);
    line-height: 1.45;
    color: var(--text-muted);
  }

  .peers {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 10px;
  }

  .chip {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-input);
    padding: 6px 7px 6px 10px;
    font-size: var(--text-xs);
    color: var(--text-secondary);
    transition:
      background var(--transition),
      border-color var(--transition);
  }

  .chip :global(svg) {
    flex-shrink: 0;
    color: var(--text-muted);
  }

  @media (hover: hover) {
    .chip.peer:hover:not(:disabled) {
      background: var(--bg-hover);
      border-color: var(--accent);
    }
  }

  .chip:disabled {
    opacity: 0.55;
  }

  .chip.incoming {
    border-color: color-mix(in srgb, var(--accent) 45%, transparent);
    background: var(--accent-dim);
  }

  .chip-name {
    font-weight: 600;
    color: var(--text-primary);
  }

  .chip-sub {
    color: var(--text-muted);
  }

  .chip-action {
    display: inline-flex;
    align-items: center;
    border-radius: var(--radius-sm);
    padding: 3px 8px;
    font-size: var(--text-2xs);
    font-weight: 700;
    transition: opacity var(--transition);
  }

  .chip-action.accept {
    background: var(--accent-solid);
    color: var(--on-accent);
  }

  .chip-action.decline {
    color: var(--text-secondary);
  }

  @media (hover: hover) {
    button.chip-action:hover:not(:disabled) {
      opacity: 0.85;
    }
  }

  @media (hover: hover) {
    button.chip-action.decline:hover:not(:disabled) {
      background: var(--bg-hover);
      color: var(--text-primary);
    }
  }

  @media (max-width: 640px) {
    .head {
      flex-wrap: wrap;
    }

    .who {
      order: 3;
      flex: 1 0 100%;
      margin-top: 4px;
    }

    .status {
      margin-left: auto;
    }

    .chip {
      width: 100%;
    }

    .chip.peer .chip-action {
      margin-left: auto;
    }

    .chip.incoming .chip-action.decline {
      margin-left: auto;
    }
  }
</style>
