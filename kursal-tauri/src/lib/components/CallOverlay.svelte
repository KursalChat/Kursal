<script lang="ts">
  import {
    Mic,
    MicOff,
    Headphones,
    HeadphoneOff,
    PhoneOff,
    ChevronDown,
    ChevronUp,
    ShieldCheck,
    ShieldAlert,
    Info,
    Video,
    VideoOff,
    FlipHorizontal2,
    Check,
    Volume2,
  } from '@lucide/svelte';
  import { fly } from 'svelte/transition';
  import { cubicOut } from 'svelte/easing';
  import { prefersReducedMotion } from 'svelte/motion';
  import { t } from '#lib/i18n/index.js';
  import { isMobile } from '#lib/api/window.js';
  import Avatar from '#lib/components/Avatar.svelte';
  import { callState } from '#lib/state/call.svelte.js';
  import { contactsState } from '#lib/state/contacts.svelte.js';
  import { prefsState } from '#lib/state/prefs.svelte.js';
  import { qualityKey, khz } from '#lib/utils/callQuality.js';
  import { createCallElapsed } from '#lib/utils/callElapsed.svelte.js';
  import { dismissable } from '#lib/utils/dismiss.js';
  import { snapDrag } from '#lib/utils/snapDrag.js';
  import { drawFrame } from '#lib/call/video.js';
  import { cameraName } from '#lib/call/cameraName.js';

  type Menu = 'input' | 'output' | 'camera' | 'info';

  const SELF_VIEW_DRAG = {
    storageKey: 'kursal_call_self_view_pos',
    fallback: { x: 1, y: 1 },
    within: 'parent',
    margin: 12,
    stopsX: [0, 1],
    stopsY: [0, 1],
  } as const;

  const canPickAudio = !isMobile;

  const contact = $derived(callState.contactId ? contactsState.getById(callState.contactId) : null);

  const phase = $derived(callState.status);
  const isOutgoing = $derived(phase === 'ringing_out');
  const isConnected = $derived(phase === 'connected');
  const ringing = $derived(phase !== 'connected');
  const showSpeaker = $derived(isMobile && isConnected);

  const open = $derived(
    callState.expanded &&
      (phase === 'ringing_out' || phase === 'connecting' || phase === 'connected')
  );

  const timer = createCallElapsed(
    () => isConnected,
    () => callState.startedAt
  );

  const phaseLabel = $derived(
    isConnected ? timer.label : isOutgoing ? t('chat.call.ringing') : t('chat.call.connecting')
  );

  const voiceLevel = $derived(callState.peerSpeaking ? callState.remoteLevel : 0);
  const micGlow = $derived(isConnected && !callState.muted ? callState.micLevel : 0);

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

  let remoteCanvas = $state<HTMLCanvasElement | null>(null);
  let selfCanvas = $state<HTMLCanvasElement | null>(null);

  const DEFAULT_AR = 16 / 9;
  let remoteAr = $state(DEFAULT_AR);
  let localAr = $state(DEFAULT_AR);

  function clampAr(w: number, h: number): number {
    if (!w || !h) return DEFAULT_AR;
    return Math.min(16 / 9, Math.max(9 / 16, w / h));
  }

  $effect(() => {
    if (!open || !callState.remoteVideo || !remoteCanvas) {
      callState.setRemoteFrameSink(null);
      remoteAr = DEFAULT_AR;
      return;
    }
    const canvas = remoteCanvas;
    const ctx = canvas.getContext('2d');
    callState.setRemoteFrameSink((frame, rotation) => {
      const size = drawFrame(canvas, ctx, frame, rotation);
      remoteAr = clampAr(size.width, size.height);
      frame.close();
    });
    return () => callState.setRemoteFrameSink(null);
  });

  $effect(() => {
    if (!open || !callState.localVideo || !selfCanvas) {
      callState.setLocalFrameSink(null);
      localAr = DEFAULT_AR;
      return;
    }
    const canvas = selfCanvas;
    const ctx = canvas.getContext('2d');
    callState.setLocalFrameSink((frame, rotation) => {
      const size = drawFrame(canvas, ctx, frame, rotation);
      localAr = clampAr(size.width, size.height);
      frame.close();
    });
    return () => callState.setLocalFrameSink(null);
  });

  let stageW = $state(0);
  let stageH = $state(0);

  const remoteBox = $derived.by(() => {
    if (!callState.remoteVideo) return null;
    const w = Math.min(stageW, stageH * remoteAr);
    return { w, h: w / remoteAr };
  });

  const selfBox = $derived.by(() => {
    const long = Math.min(240, Math.max(120, Math.max(stageW, stageH) * 0.28));
    return localAr >= 1 ? { w: long, h: long / localAr } : { w: long * localAr, h: long };
  });

  const avatarSize = $derived(stageH > 0 && stageH < 320 ? 96 : 132);

  const mirrorSelf = $derived(
    prefsState.mirrorSelfView && callState.cameraFacing !== 'environment'
  );

  let overlayEl = $state<HTMLDivElement | null>(null);
  let menu = $state<Menu | null>(null);
  let menuAnchor = $state<HTMLElement | null>(null);

  $effect(() => {
    overlayEl?.focus({ preventScroll: true });
  });

  $effect(() => {
    if (!open || (menu === 'camera' && !isConnected)) menu = null;
  });

  function toggleMenu(kind: Menu, e: MouseEvent) {
    if (menu === kind) {
      menu = null;
      return;
    }
    menuAnchor = e.currentTarget as HTMLElement;
    menu = kind;
    if (kind === 'camera') void callState.refreshCameras();
    else if (kind !== 'info') void callState.refreshDevices();
  }

  function closeMenu() {
    menu = null;
  }

  function closeInfo() {
    if (menu === 'info') menu = null;
  }

  function pickDevice(kind: 'input' | 'output', name: string | null) {
    menu = null;
    void callState.selectDevice(kind, name);
  }

  function pickCamera(id: string) {
    menu = null;
    void callState.selectCamera(id);
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key !== 'Escape' || menu || !overlayEl?.contains(document.activeElement)) return;
    callState.minimize();
  }

  const muteLabel = $derived(callState.muted ? t('chat.call.unmute') : t('chat.call.mute'));
  const deafenLabel = $derived(
    callState.deafened ? t('chat.call.undeafen') : t('chat.call.deafen')
  );
  const cameraLabel = $derived(
    callState.cameraDenied
      ? t('chat.call.cameraDenied')
      : callState.localVideo
        ? t('chat.call.cameraOff')
        : t('chat.call.cameraOn')
  );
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
    transition:fly={{ y: 24, duration: prefersReducedMotion.current ? 0 : 220, easing: cubicOut }}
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
              class="shield"
              class:ok={contact.verified}
              title={contact.verified ? t('chat.call.verified') : t('chat.call.unverified')}
            >
              {#if contact.verified}<ShieldCheck size={13} />{:else}<ShieldAlert size={13} />{/if}
            </span>
            <span class="top-name-text">{contact.displayName}</span>
          </span>
          <span class="phase" class:live={isConnected}>{phaseLabel}</span>
        {/if}
      </div>

      {#if quality}
        <div class="info-wrap">
          <button
            class="icon-btn"
            aria-label={t('chat.call.qualityInfo')}
            aria-expanded={menu === 'info'}
            onclick={(e) => toggleMenu('info', e)}
          >
            <Info size={18} />
          </button>
          <div
            class="quality-tip"
            class:open={menu === 'info'}
            role="tooltip"
            use:dismissable={{ onDismiss: closeInfo, anchors: [menuAnchor] }}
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

    <div class="stage" data-tauri-drag-region bind:clientWidth={stageW} bind:clientHeight={stageH}>
      {#if videoMode}
        <div
          class="remote"
          class:off={!callState.remoteVideo}
          style:width={remoteBox ? `${remoteBox.w}px` : null}
          style:height={remoteBox ? `${remoteBox.h}px` : null}
        >
          {#if callState.remoteVideo}
            <canvas class="media" bind:this={remoteCanvas}></canvas>
          {:else}
            <Avatar name={contact.displayName} src={contact.avatarPath} size={112} />
          {/if}
          {#if isConnected && (callState.peerDeafened || callState.peerMuted)}
            <span
              class="peer-state"
              title={callState.peerDeafened
                ? t('chat.call.peerDeafened')
                : t('chat.call.peerMuted')}
            >
              {#if callState.peerDeafened}<HeadphoneOff size={15} />{:else}<MicOff size={15} />{/if}
            </span>
          {/if}
        </div>

        {#if callState.localVideo}
          <div
            class="self"
            role="group"
            aria-label={t('chat.call.you')}
            style:width="{selfBox.w}px"
            style:height="{selfBox.h}px"
            use:snapDrag={SELF_VIEW_DRAG}
          >
            <canvas class="media" class:mirrored={mirrorSelf} bind:this={selfCanvas}></canvas>
            {#if callState.cameraFacing !== 'environment'}
              <button
                class="self-btn"
                aria-label={t('chat.call.mirrorSelfView')}
                title={t('chat.call.mirrorSelfView')}
                aria-pressed={prefsState.mirrorSelfView}
                onclick={() => prefsState.toggleMirrorSelfView()}
              >
                <FlipHorizontal2 size={14} />
              </button>
            {/if}
          </div>
        {/if}
      {:else}
        <div class="solo">
          <div class="avatar-wrap" class:ringing style="--lvl:{voiceLevel}; --ava:{avatarSize}px">
            <span class="halo"></span>
            {#if ringing}<span class="halo echo"></span>{/if}
            <div class="avatar-core">
              <Avatar name={contact.displayName} src={contact.avatarPath} size={avatarSize} />
              {#if isConnected && (callState.peerDeafened || callState.peerMuted)}
                <div
                  class="voice-badge"
                  title={callState.peerDeafened
                    ? t('chat.call.peerDeafened')
                    : t('chat.call.peerMuted')}
                >
                  {#if callState.peerDeafened}
                    <HeadphoneOff size={22} />
                  {:else}
                    <MicOff size={22} />
                  {/if}
                </div>
              {/if}
            </div>
          </div>

          <div class="identity" data-tauri-drag-region>
            <h2 class="name">{contact.displayName}</h2>
            <div class="phase" class:live={isConnected}>{phaseLabel}</div>
            <div class="trust" class:ok={contact.verified}>
              {#if contact.verified}
                <ShieldCheck size={13} />
                <span>{t('chat.call.verified')}</span>
              {:else}
                <ShieldAlert size={13} />
                <span>{t('chat.call.unverified')}</span>
              {/if}
            </div>
          </div>
        </div>
      {/if}
    </div>

    <div class="controls" class:dense={showSpeaker}>
      <div class="ctl-group">
        <div class="ctl-split">
          <button
            class="round"
            class:active={callState.muted}
            style="--glow:{micGlow}"
            aria-pressed={callState.muted}
            aria-label={muteLabel}
            onclick={() => callState.toggleMute()}
          >
            {#if callState.muted}<MicOff size={20} />{:else}<Mic size={20} />{/if}
          </button>
          {#if canPickAudio}
            {@render caret('input', t('chat.call.microphone'))}
            {#if menu === 'input'}{@render deviceMenu('input')}{/if}
          {/if}
        </div>
        <span class="ctl-label">{muteLabel}</span>
      </div>

      <div class="ctl-group">
        <div class="ctl-split">
          <button
            class="round"
            class:active={callState.deafened}
            aria-pressed={callState.deafened}
            aria-label={deafenLabel}
            onclick={() => callState.toggleDeafen()}
          >
            {#if callState.deafened}<HeadphoneOff size={20} />{:else}<Headphones size={20} />{/if}
          </button>
          {#if canPickAudio}
            {@render caret('output', t('chat.call.output'))}
            {#if menu === 'output'}{@render deviceMenu('output')}{/if}
          {/if}
        </div>
        <span class="ctl-label">{deafenLabel}</span>
      </div>

      {#if showSpeaker}
        <div class="ctl-group">
          <button
            class="round"
            class:active={callState.speaker}
            aria-pressed={callState.speaker}
            aria-label={t('chat.call.speaker')}
            onclick={() => callState.toggleSpeaker()}
          >
            <Volume2 size={20} />
          </button>
          <span class="ctl-label">{t('chat.call.speaker')}</span>
        </div>
      {/if}

      {#if isConnected}
        <div class="ctl-group">
          {#if callState.canSendVideo}
            <div class="ctl-split">
              <button
                class="round"
                class:active={callState.localVideo}
                class:denied={callState.cameraDenied}
                aria-pressed={callState.localVideo}
                aria-label={cameraLabel}
                onclick={() => callState.toggleCamera()}
              >
                {#if callState.localVideo}<Video size={20} />{:else}<VideoOff size={20} />{/if}
              </button>
              {#if callState.cameras.length > 1}
                {@render caret('camera', t('chat.call.selectCamera'))}
              {/if}
              {#if menu === 'camera'}
                <div
                  class="menu end"
                  role="menu"
                  use:dismissable={{ onDismiss: closeMenu, anchors: [menuAnchor] }}
                >
                  <div class="menu-head">{t('chat.call.cameraOn')}</div>
                  {#each callState.cameras as cam (cam.id)}
                    {@render menuItem(cameraName(cam), cam.id === callState.selectedCameraId, () =>
                      pickCamera(cam.id)
                    )}
                  {/each}
                </div>
              {/if}
            </div>
            <span class="ctl-label">{cameraLabel}</span>
          {:else}
            <button
              class="round"
              disabled
              aria-label={t('chat.call.cameraOn')}
              title={t('chat.call.videoUnsupported')}
            >
              <VideoOff size={20} />
            </button>
            <span class="ctl-label">{t('chat.call.cameraOn')}</span>
          {/if}
        </div>
      {/if}

      <div class="ctl-group">
        <button
          class="round decline"
          aria-label={t('chat.call.hangup')}
          onclick={() => callState.end()}
        >
          <PhoneOff size={20} />
        </button>
        <span class="ctl-label">{t('chat.call.hangup')}</span>
      </div>
    </div>
  </div>
{/if}

{#snippet caret(kind: Menu, label: string)}
  <button
    class="caret"
    class:open={menu === kind}
    aria-haspopup="menu"
    aria-expanded={menu === kind}
    aria-label={label}
    title={label}
    onclick={(e) => toggleMenu(kind, e)}
  >
    <ChevronUp size={12} />
  </button>
{/snippet}

{#snippet menuItem(label: string, checked: boolean, onpick: () => void)}
  <button class="menu-item" role="menuitemradio" aria-checked={checked} onclick={onpick}>
    <span class="menu-check">
      {#if checked}<Check size={13} />{/if}
    </span>
    <span class="menu-text">{label}</span>
  </button>
{/snippet}

{#snippet deviceMenu(kind: 'input' | 'output')}
  {@const devices = callState.devices}
  {@const names = (kind === 'input' ? devices?.inputs : devices?.outputs) ?? []}
  {@const selected = (kind === 'input' ? devices?.selectedInput : devices?.selectedOutput) ?? null}
  <div class="menu" role="menu" use:dismissable={{ onDismiss: closeMenu, anchors: [menuAnchor] }}>
    <div class="menu-head">
      {kind === 'input' ? t('chat.call.microphone') : t('chat.call.output')}
    </div>
    {@render menuItem(t('chat.call.systemDefault'), selected === null, () =>
      pickDevice(kind, null)
    )}
    {#each names as name (name)}
      {@render menuItem(name, selected === name, () => pickDevice(kind, name))}
    {/each}
    {#if devices && names.length === 0}
      <div class="menu-empty">{t('chat.call.noDevices')}</div>
    {/if}
  </div>
{/snippet}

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
  .icon-btn:active {
    transform: scale(0.94);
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

  .stage {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .solo {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 22px;
  }

  .avatar-wrap {
    position: relative;
    width: var(--ava);
    height: var(--ava);
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .avatar-core {
    position: relative;
    z-index: 2;
    border-radius: 50%;
    box-shadow: var(--shadow-2);
  }
  .halo {
    position: absolute;
    inset: -14px;
    border-radius: 50%;
    background: color-mix(in srgb, var(--success) 26%, transparent);
    transform: scale(calc(0.84 + var(--lvl, 0) * 0.16));
    opacity: calc(var(--lvl, 0) * 1.4);
    transition:
      transform 0.14s ease-out,
      opacity 0.2s ease-out;
  }
  .avatar-wrap.ringing .halo {
    background: color-mix(in srgb, var(--accent) 30%, transparent);
    animation: halo-pulse 2.2s ease-out infinite;
  }
  .avatar-wrap.ringing .halo.echo {
    animation-delay: 1.1s;
  }
  @keyframes halo-pulse {
    from {
      transform: scale(0.84);
      opacity: 0.9;
    }
    to {
      transform: scale(1.08);
      opacity: 0;
    }
  }
  .voice-badge {
    position: absolute;
    bottom: 0;
    right: 0;
    z-index: 3;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 40px;
    height: 40px;
    border-radius: 50%;
    background: var(--danger);
    color: #fff;
    border: 3px solid var(--bg-primary);
    box-shadow: 0 2px 10px rgba(0, 0, 0, 0.4);
  }

  .identity {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    text-align: center;
  }
  .name {
    font-size: var(--text-2xl);
    font-weight: 600;
    color: var(--text-primary);
    margin: 0;
    max-width: min(300px, 80vw);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .phase {
    font-family: var(--font-mono);
    font-size: var(--text-sm);
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.02em;
  }
  .phase.live {
    color: var(--accent-hover);
  }
  .top-title .phase {
    font-size: var(--text-2xs);
  }
  .trust {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    margin-top: 4px;
    padding: 3px 10px;
    border-radius: 999px;
    font-size: var(--text-2xs);
    font-weight: 500;
    color: var(--warning);
    background: color-mix(in srgb, var(--warning) 14%, transparent);
  }
  .trust.ok {
    color: var(--success);
    background: color-mix(in srgb, var(--success) 14%, transparent);
  }

  .remote {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    overflow: hidden;
    border-radius: var(--radius-lg);
    background: #000;
  }
  .remote.off {
    width: 100%;
    height: 100%;
    background: var(--surface-soft);
    border: 1px solid var(--border);
  }
  .media {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  .mirrored {
    transform: scaleX(-1);
  }
  .peer-state {
    position: absolute;
    top: 10px;
    left: 10px;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 30px;
    height: 30px;
    border-radius: 50%;
    color: #fff;
    background: var(--danger);
    box-shadow: 0 2px 8px rgba(0, 0, 0, 0.35);
  }
  .self {
    position: absolute;
    top: 0;
    left: 0;
    z-index: 2;
    overflow: hidden;
    border-radius: var(--radius-md);
    background: #000;
    border: 1px solid var(--border-light);
    box-shadow: var(--shadow-3);
    cursor: grab;
    user-select: none;
    -webkit-user-select: none;
    transition:
      translate 0.42s cubic-bezier(0.2, 1.1, 0.3, 1),
      scale 0.18s ease;
  }
  .self:global([data-dragging]) {
    cursor: grabbing;
    scale: 1.04;
  }
  .self-btn {
    position: absolute;
    top: 6px;
    right: 6px;
    width: 26px;
    height: 26px;
    border-radius: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    background: var(--bg-primary);
    border: 1px solid var(--border);
    opacity: 0.6;
    transition:
      opacity var(--transition),
      color var(--transition);
  }
  @media (hover: hover) {
    .self-btn:hover {
      opacity: 1;
      color: var(--text-primary);
    }
  }
  @supports (background: color-mix(in srgb, red 50%, transparent)) {
    .self-btn {
      background: color-mix(in srgb, var(--bg-primary) 70%, transparent);
    }
  }

  .controls {
    position: relative;
    z-index: 3;
    display: grid;
    grid-auto-flow: column;
    grid-auto-columns: 76px;
    justify-content: center;
    column-gap: 14px;
  }
  .ctl-group {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  .ctl-label {
    max-width: 100%;
    font-size: var(--text-2xs);
    color: var(--text-muted);
    text-align: center;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  @media (max-width: 420px) {
    .controls {
      grid-auto-columns: 68px;
      column-gap: 8px;
    }
    .controls.dense {
      grid-auto-columns: 62px;
      column-gap: 4px;
    }
    .controls.dense .round {
      width: 52px;
      height: 52px;
    }
  }
  .ctl-split {
    position: relative;
    display: flex;
  }
  .caret {
    position: absolute;
    right: -2px;
    bottom: -2px;
    width: 22px;
    height: 22px;
    border-radius: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    background: var(--bg-tertiary);
    border: 1px solid var(--border);
    transition:
      color var(--transition),
      background var(--transition);
  }
  @media (hover: hover) {
    .caret:hover {
      color: var(--text-primary);
      background: var(--surface-soft);
    }
  }
  .caret :global(svg) {
    transition: transform var(--transition);
  }
  .caret.open {
    color: var(--text-primary);
    background: var(--surface-soft);
  }
  .caret.open :global(svg) {
    transform: rotate(180deg);
  }

  @media (pointer: coarse) {
    .icon-btn::before,
    .self-btn::before,
    .caret::before {
      content: '';
      position: absolute;
      width: 44px;
      height: 44px;
    }
    .icon-btn::before {
      top: -2px;
      left: -2px;
      border-radius: 50%;
    }
    .self-btn::before {
      top: -6px;
      right: -6px;
    }
    .caret::before {
      top: -3px;
      left: -3px;
      border-radius: 50%;
    }
  }

  .menu {
    position: absolute;
    bottom: calc(100% + 10px);
    left: 0;
    z-index: 4;
    display: flex;
    flex-direction: column;
    gap: 2px;
    width: max-content;
    min-width: 200px;
    max-width: min(300px, calc(100vw - 32px));
    max-height: min(360px, 50vh);
    overflow-y: auto;
    padding: 6px;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-3);
    animation: menu-in 0.14s ease-out;
  }
  .menu.end {
    left: auto;
    right: 0;
  }
  @keyframes menu-in {
    from {
      opacity: 0;
      transform: translateY(4px);
    }
  }
  .menu-head {
    padding: 6px 10px 4px;
    font-size: var(--text-2xs);
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-muted);
  }
  .menu-item {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    padding: 7px 10px;
    border-radius: var(--radius-sm);
    font-size: var(--text-sm);
    color: var(--text-secondary);
    text-align: left;
    transition:
      background var(--transition),
      color var(--transition);
  }
  @media (hover: hover) {
    .menu-item:hover {
      color: var(--text-primary);
      background: var(--bg-hover);
    }
  }
  .menu-item[aria-checked='true'] {
    color: var(--text-primary);
  }
  .menu-check {
    display: flex;
    flex: 0 0 13px;
    color: var(--accent-hover);
  }
  .menu-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .menu-empty {
    padding: 6px 10px;
    font-size: var(--text-xs);
    color: var(--text-muted);
  }

  .round {
    width: 56px;
    height: 56px;
    border-radius: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-primary);
    background: var(--surface-soft);
    border: 1px solid var(--border);
    box-shadow: 0 0 0 calc(var(--glow, 0) * 3px)
      color-mix(in srgb, var(--success) calc(var(--glow, 0) * 75%), transparent);
    transition:
      background var(--transition),
      color var(--transition),
      transform var(--transition),
      box-shadow 0.14s ease-out;
  }
  @media (hover: hover) {
    .round:hover {
      transform: scale(1.05);
    }
  }
  .round:active {
    transform: scale(0.95);
  }
  .round:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }
  .round:disabled:active {
    transform: none;
  }
  @media (hover: hover) {
    .round:disabled:hover {
      transform: none;
    }
  }
  .round.active {
    background: var(--accent-dim);
    color: var(--accent-hover);
    border-color: color-mix(in srgb, var(--accent) 40%, transparent);
  }
  .round.denied {
    color: var(--danger);
    border-color: color-mix(in srgb, var(--danger) 40%, transparent);
  }
  .round.decline {
    color: #fff;
    background: var(--danger);
    border-color: transparent;
  }
  @media (hover: hover) {
    .round.decline:hover {
      filter: brightness(1.08);
    }
  }

  @media (max-height: 520px) {
    .call-overlay {
      gap: 8px;
      padding-bottom: calc(12px + var(--safe-bottom));
    }
    .solo {
      gap: 12px;
    }
    .trust,
    .ctl-label {
      display: none;
    }
    .round {
      width: 48px;
      height: 48px;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .halo,
    .self {
      transition: none;
    }
    .avatar-wrap.ringing .halo {
      animation: none;
      opacity: 0.6;
      transform: none;
    }
    .menu {
      animation: none;
    }
  }
</style>
