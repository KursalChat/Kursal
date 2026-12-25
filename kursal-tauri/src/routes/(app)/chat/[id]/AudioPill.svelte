<script lang="ts">
  import { Play, Pause, X } from '@lucide/svelte';
  import { t } from '#lib/i18n/index.js';
  import { formatClockFromSeconds } from '#lib/utils/duration.js';
  import { snapDrag } from '#lib/utils/snapDrag.js';
  import { getChatContext } from './chatContext.svelte';

  const PILL_DRAG = {
    storageKey: 'kursal_audio_pill_pos',
    fallback: { x: 0.5, y: 0 },
    within: 'parent',
    margin: 10,
    stopsX: [0, 0.5, 1],
  } as const;

  const { audio, scroll } = getChatContext();

  const progress = $derived(audio.known ? Math.min(1, audio.currentTime / audio.duration) : 0);
</script>

<div class="zone">
  {#if audio.track && !audio.inView}
    {const track = $derived(audio.track)}
    <div class="pill" {@attach snapDrag(PILL_DRAG)}>
      <button
        class="mini"
        onclick={() => audio.toggle(track)}
        aria-label={audio.paused ? t('chat.audio.play') : t('chat.audio.pause')}
      >
        {#if audio.paused}
          <Play size={14} fill="currentColor" />
        {:else}
          <Pause size={14} fill="currentColor" />
        {/if}
      </button>
      <button
        class="info"
        onclick={() => void scroll.jumpToMessage(track.id)}
        title={t('chat.media.showInChat')}
      >
        <span class="name">{track.name}</span>
        <span class="time">
          {formatClockFromSeconds(audio.currentTime)}
          {#if audio.known}/ {formatClockFromSeconds(audio.duration)}{/if}
        </span>
      </button>
      <button class="mini close" onclick={audio.stop} aria-label={t('common.close')}>
        <X size={14} />
      </button>
      <span class="progress" style:scale="{progress} 1"></span>
    </div>
  {/if}
</div>

<style>
  /* Stops above the composer, so the pill can't be dropped behind it. */
  .zone {
    position: absolute;
    inset: 0 0 var(--composer-h, 76px) 0;
    z-index: 14;
    pointer-events: none;
  }
  .pill {
    position: absolute;
    top: 0;
    left: 0;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px;
    overflow: hidden;
    pointer-events: auto;
    background: var(--surface);
    border: 1px solid var(--border-light);
    border-radius: 999px;
    box-shadow: var(--shadow-2);
    cursor: grab;
    user-select: none;
    -webkit-user-select: none;
    -webkit-touch-callout: none;
    transition:
      translate 0.42s cubic-bezier(0.2, 1.1, 0.3, 1),
      scale 0.18s ease,
      box-shadow 0.18s ease;
    animation: pill-in 0.2s cubic-bezier(0.34, 1.56, 0.64, 1);
  }
  .pill:global([data-dragging]) {
    cursor: grabbing;
    scale: 1.05;
    box-shadow: var(--shadow-3);
  }
  @keyframes pill-in {
    from {
      opacity: 0;
      transform: scale(0.9);
    }
  }
  .info {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    min-width: 0;
    max-width: 150px;
    cursor: inherit;
  }
  .name {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--text-xs);
    font-weight: 600;
    line-height: 1.25;
    color: var(--text-primary);
  }
  .time {
    font-family: var(--font-mono);
    font-size: var(--text-2xs);
    line-height: 1.2;
    font-variant-numeric: tabular-nums;
    color: var(--text-secondary);
  }
  .mini {
    position: relative;
    width: 30px;
    height: 30px;
    flex-shrink: 0;
    border-radius: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--on-accent);
    background: var(--accent-solid);
    transition:
      background var(--transition),
      color var(--transition),
      filter var(--transition);
  }
  .mini.close {
    color: var(--text-secondary);
    background: var(--bg-hover);
  }
  @media (hover: hover) {
    .mini:hover {
      filter: brightness(1.1);
    }
    .mini.close:hover {
      color: var(--text-primary);
      background: var(--surface-soft);
    }
  }
  .progress {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: 2px;
    background: var(--accent);
    transform-origin: left;
    pointer-events: none;
  }

  @media (pointer: coarse) {
    .mini::before {
      content: '';
      position: absolute;
      inset: -7px -4px;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .pill {
      transition: none;
      animation: none;
    }
  }
</style>
