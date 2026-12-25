<script lang="ts">
  import {
    Mic,
    MicOff,
    Headphones,
    HeadphoneOff,
    PhoneOff,
    ChevronUp,
    Video,
    VideoOff,
    Check,
    Volume2,
  } from '@lucide/svelte';
  import { t } from '#lib/i18n/index.js';
  import { isMobile } from '#lib/api/window.js';
  import { callState } from '#lib/state/call.svelte.js';
  import { dismissable } from '#lib/utils/dismiss.js';
  import { cameraName } from '#lib/call/cameraName.js';

  type Menu = 'input' | 'output' | 'camera';

  let {
    open,
    isConnected,
    menuOpen = $bindable(false),
  }: { open: boolean; isConnected: boolean; menuOpen?: boolean } = $props();

  const canPickAudio = !isMobile;
  const showSpeaker = $derived(isMobile && isConnected);
  const micGlow = $derived(isConnected && !callState.muted ? callState.micLevel : 0);

  let menu = $state<Menu | null>(null);
  let menuAnchor = $state<HTMLElement | null>(null);

  $effect(() => {
    if (!open || (menu === 'camera' && !isConnected)) menu = null;
  });

  $effect(() => {
    menuOpen = menu !== null;
  });

  function toggleMenu(kind: Menu, e: MouseEvent) {
    if (menu === kind) {
      menu = null;
      return;
    }
    menuAnchor = e.currentTarget as HTMLElement;
    menu = kind;
    if (kind === 'camera') void callState.refreshCameras();
    else void callState.refreshDevices();
  }

  function closeMenu() {
    menu = null;
  }

  function pickDevice(kind: 'input' | 'output', name: string | null) {
    menu = null;
    void callState.selectDevice(kind, name);
  }

  function pickCamera(id: string) {
    menu = null;
    void callState.selectCamera(id);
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

<div class={['controls', { dense: showSpeaker }]}>
  <div class="ctl-group">
    <div class="ctl-split">
      <button
        class={['round', { active: callState.muted }]}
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
        class={['round', { active: callState.deafened }]}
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
        class={['round', { active: callState.speaker }]}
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
            class={['round', { active: callState.localVideo, denied: callState.cameraDenied }]}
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
              {@attach dismissable(() => ({ onDismiss: closeMenu, anchors: [menuAnchor] }))}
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

{#snippet caret(kind: Menu, label: string)}
  <button
    class={['caret', { open: menu === kind }]}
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
  {const devices = $derived(callState.devices)}
  {const names = $derived((kind === 'input' ? devices?.inputs : devices?.outputs) ?? [])}
  {const selected = $derived(
    (kind === 'input' ? devices?.selectedInput : devices?.selectedOutput) ?? null
  )}
  <div
    class="menu"
    role="menu"
    {@attach dismissable(() => ({ onDismiss: closeMenu, anchors: [menuAnchor] }))}
  >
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
    .caret::before {
      content: '';
      position: absolute;
      top: -3px;
      left: -3px;
      width: 44px;
      height: 44px;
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
    color: var(--on-accent);
    background: var(--danger);
    border-color: transparent;
  }
  @media (hover: hover) {
    .round.decline:hover {
      filter: brightness(1.08);
    }
  }

  @media (max-height: 520px) {
    .ctl-label {
      display: none;
    }
    .round {
      width: 48px;
      height: 48px;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .menu {
      animation: none;
    }
  }
</style>
