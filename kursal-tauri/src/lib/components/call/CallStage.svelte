<script lang="ts">
  import { MicOff, HeadphoneOff, ShieldCheck, ShieldAlert, FlipHorizontal2 } from '@lucide/svelte';
  import { t } from '#lib/i18n/index.js';
  import Avatar from '#lib/components/Avatar.svelte';
  import { callState } from '#lib/state/call.svelte.js';
  import { prefsState } from '#lib/state/prefs.svelte.js';
  import { snapDrag } from '#lib/utils/snapDrag.js';
  import { drawFrame } from '#lib/call/video.js';
  import type { ContactResponse } from '#lib/types.js';

  let {
    contact,
    open,
    isConnected,
    ringing,
    videoMode,
    phaseLabel,
  }: {
    contact: ContactResponse;
    open: boolean;
    isConnected: boolean;
    ringing: boolean;
    videoMode: boolean;
    phaseLabel: string;
  } = $props();

  const SELF_VIEW_DRAG = {
    storageKey: 'kursal_call_self_view_pos',
    fallback: { x: 1, y: 1 },
    within: 'parent',
    margin: 12,
    stopsX: [0, 1],
    stopsY: [0, 1],
  } as const;

  const voiceLevel = $derived(callState.peerSpeaking ? callState.remoteLevel : 0);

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
</script>

<div class="stage" data-tauri-drag-region bind:clientWidth={stageW} bind:clientHeight={stageH}>
  {#if videoMode}
    <div
      class={['remote', { off: !callState.remoteVideo }]}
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
          title={callState.peerDeafened ? t('chat.call.peerDeafened') : t('chat.call.peerMuted')}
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
        {@attach snapDrag(SELF_VIEW_DRAG)}
      >
        <canvas class={['media', { mirrored: mirrorSelf }]} bind:this={selfCanvas}></canvas>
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
      <div class={['avatar-wrap', { ringing }]} style="--lvl:{voiceLevel}; --ava:{avatarSize}px">
        <span class="halo"></span>
        {#if ringing}<span class="halo echo"></span>{/if}
        <div class="avatar-core">
          <Avatar name={contact.displayName} src={contact.avatarPath} size={avatarSize} />
          {#if isConnected && (callState.peerDeafened || callState.peerMuted)}
            <div
              class="voice-badge"
              title={
                callState.peerDeafened ? t('chat.call.peerDeafened') : t('chat.call.peerMuted')
              }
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
        <div class={['phase', { live: isConnected }]}>{phaseLabel}</div>
        <div class={['trust', { ok: contact.verified }]}>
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

<style>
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
    color: var(--on-media);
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
    background: var(--media-bg);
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
    color: var(--on-media);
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
    background: var(--media-bg);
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

  @media (pointer: coarse) {
    .self-btn::before {
      content: '';
      position: absolute;
      top: -6px;
      right: -6px;
      width: 44px;
      height: 44px;
    }
  }

  @media (max-height: 520px) {
    .solo {
      gap: 12px;
    }
    .trust {
      display: none;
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
  }
</style>
