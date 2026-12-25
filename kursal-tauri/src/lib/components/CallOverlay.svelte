<script lang="ts">
  import { ChevronDown, ShieldCheck, ShieldAlert, Info } from '@lucide/svelte';
  import { fly } from 'svelte/transition';
  import { cubicOut } from 'svelte/easing';
  import { viewport } from '#lib/state/viewport.svelte.js';
  import { t } from '#lib/i18n/index.js';
  import { callState } from '#lib/state/call.svelte.js';
  import { contactsState } from '#lib/state/contacts.svelte.js';
  import { qualityKey, khz } from '#lib/utils/callQuality.js';
  import { createCallElapsed } from '#lib/utils/callElapsed.svelte.js';
  import { dismissable } from '#lib/utils/dismiss.js';
  import { trapFocus } from '#lib/utils/focusTrap.js';
  import { layer } from '#lib/state/overlays.svelte.js';
  import CallStage from './call/CallStage.svelte';
  import CallControls from './call/CallControls.svelte';

  const contact = $derived(callState.contactId ? contactsState.getById(callState.contactId) : null);

  const phase = $derived(callState.status);
  const isOutgoing = $derived(phase === 'ringing_out');
  const isConnected = $derived(phase === 'connected');
  const ringing = $derived(phase !== 'connected');

  const open = $derived(callState.fullscreen);

  const timer = createCallElapsed(
    () => isConnected,
    () => callState.startedAt
  );

  const phaseLabel = $derived(
    isConnected ? timer.label : isOutgoing ? t('chat.call.ringing') : t('chat.call.connecting')
  );

  const QUALITY_LABEL_KEYS = {
    low: 'chat.call.qualityLow',
    medium: 'chat.call.qualityMedium',
    high: 'chat.call.qualityHigh',
  } as const;

  const quality = $derived.by(() => {
    const r = callState.sampleRate;
    if (r === null) return null;
    return { label: t(QUALITY_LABEL_KEYS[qualityKey(r)]), khz: khz(r) };
  });

  const videoMode = $derived(callState.localVideo || callState.remoteVideo);

  let overlayEl = $state<HTMLDivElement | null>(null);
  let infoOpen = $state(false);
  let infoAnchor = $state<HTMLElement | null>(null);
  let controlsMenuOpen = $state(false);

  $effect(() => {
    overlayEl?.focus({ preventScroll: true });
  });

  $effect(() => {
    if (!open) infoOpen = false;
  });

  function toggleInfo(e: MouseEvent) {
    infoAnchor = e.currentTarget as HTMLElement;
    infoOpen = !infoOpen;
  }

  function closeInfo() {
    infoOpen = false;
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key !== 'Escape' || infoOpen || controlsMenuOpen) return;
    if (!overlayEl?.contains(document.activeElement)) return;
    callState.minimize();
  }
</script>

<svelte:window onkeydown={onKeydown} />

{#if open && contact}
  <div
    class="call-overlay"
    role="dialog"
    aria-modal="true"
    aria-label={contact.displayName}
    tabindex="-1"
    bind:this={overlayEl}
    {@attach layer(() => ({ onClose: () => callState.minimize(), escape: false }))}
    {@attach trapFocus()}
    transition:fly={{ y: 24, duration: viewport.reducedMotion ? 0 : 220, easing: cubicOut }}
  >
    <div class="backdrop" data-tauri-drag-region></div>

    <header class="topbar" data-tauri-drag-region="deep">
      <button
        class="icon-btn collapse"
        onclick={() => callState.minimize()}
        aria-label={t('chat.call.minimize')}
        title={t('chat.call.minimize')}
      >
        <ChevronDown size={20} />
      </button>

      <div class="top-title">
        {#if videoMode}
          <span class="top-name">
            <span
              class={['shield', { ok: contact.verified }]}
              title={contact.verified ? t('chat.call.verified') : t('chat.call.unverified')}
            >
              {#if contact.verified}<ShieldCheck size={13} />{:else}<ShieldAlert size={13} />{/if}
            </span>
            <span class="top-name-text">{contact.displayName}</span>
          </span>
          <span class={['phase', { live: isConnected }]}>{phaseLabel}</span>
        {/if}
      </div>

      {#if quality}
        <div class="info-wrap">
          <button
            class="icon-btn"
            aria-label={t('chat.call.qualityInfo')}
            aria-expanded={infoOpen}
            onclick={toggleInfo}
          >
            <Info size={18} />
          </button>
          <!-- Always mounted for hover and focus, but only a pinned tip takes Escape and back. -->
          <div
            class={['quality-tip', { open: infoOpen }]}
            role="tooltip"
            {@attach 
              infoOpen && dismissable(() => ({ onDismiss: closeInfo, anchors: [infoAnchor] }))
            }
          >
            <div class="q-row">
              <span class="q-label">{t('chat.call.quality')}</span>
              <span class="q-value">{quality.label} · {quality.khz} kHz</span>
            </div>
            {#if callState.qualityOverridden}
              <div class="q-override">
                {t('chat.call.qualityOverride', { khz: quality.khz })}
              </div>
            {/if}
          </div>
        </div>
      {/if}
    </header>

    <CallStage {contact} {open} {isConnected} {ringing} {videoMode} {phaseLabel} />

    <CallControls {open} {isConnected} bind:menuOpen={controlsMenuOpen} />
  </div>
{/if}

<style>
  .call-overlay {
    position: fixed;
    inset: 0;
    z-index: 600;
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: calc(10px + var(--safe-top)) max(14px, var(--safe-right))
      calc(22px + var(--safe-bottom)) max(14px, var(--safe-left));
    outline: none;
  }
  .backdrop {
    position: absolute;
    inset: 0;
    background: var(--bg-primary);
  }
  @supports (background: color-mix(in srgb, red 50%, transparent)) {
    .backdrop {
      background:
        radial-gradient(
          120% 80% at 50% 0%,
          color-mix(in srgb, var(--accent) 22%, transparent),
          transparent 60%
        ),
        var(--bg-primary);
    }
  }

  .topbar {
    position: relative;
    z-index: 3;
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    gap: 12px;
  }
  .icon-btn {
    position: relative;
    width: 40px;
    height: 40px;
    border-radius: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    background: var(--bg-hover);
    transition:
      color var(--transition),
      background var(--transition),
      transform var(--transition);
  }
  @media (hover: hover) {
    .icon-btn:hover {
      color: var(--text-primary);
      background: var(--surface-soft);
    }
  }
  .collapse {
    justify-self: start;
  }
  :global(html.mac) .collapse {
    margin-left: 64px;
  }
  .top-title {
    grid-column: 2;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    min-width: 0;
    max-width: min(56vw, 420px);
  }
  .top-name {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    max-width: 100%;
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
  }
  .top-name-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .shield {
    display: flex;
    flex-shrink: 0;
    color: var(--warning);
  }
  .shield.ok {
    color: var(--success);
  }
  .phase {
    font-family: var(--font-mono);
    font-size: var(--text-2xs);
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.02em;
  }
  .phase.live {
    color: var(--accent-hover);
  }

  .info-wrap {
    position: relative;
    grid-column: 3;
    justify-self: end;
  }
  .quality-tip {
    position: absolute;
    top: calc(100% + 6px);
    right: 0;
    width: max-content;
    max-width: 240px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 10px 12px;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-3);
    opacity: 0;
    transform: translateY(-4px);
    pointer-events: none;
    transition:
      opacity var(--transition),
      transform var(--transition);
  }
  .info-wrap:focus-within .quality-tip,
  .quality-tip.open {
    opacity: 1;
    transform: translateY(0);
  }
  @media (hover: hover) {
    .info-wrap:hover .quality-tip {
      opacity: 1;
      transform: translateY(0);
    }
  }
  .q-row {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .q-label {
    font-size: var(--text-2xs);
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-muted);
  }
  .q-value {
    color: var(--text-primary);
    font-weight: 600;
    font-size: var(--text-sm);
  }
  .q-override {
    font-size: var(--text-2xs);
    color: var(--warning);
    line-height: 1.5;
  }

  @media (pointer: coarse) {
    .icon-btn::before {
      content: '';
      position: absolute;
      top: -2px;
      left: -2px;
      width: 44px;
      height: 44px;
      border-radius: 50%;
    }
  }

  @media (max-height: 520px) {
    .call-overlay {
      gap: 8px;
      padding-bottom: calc(12px + var(--safe-bottom));
    }
  }
</style>
