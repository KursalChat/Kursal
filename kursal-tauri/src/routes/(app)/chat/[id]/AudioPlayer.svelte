<script lang="ts">
  import { Play, Pause } from '@lucide/svelte';
  import { t } from '#lib/i18n/index.js';
  import { formatClockFromSeconds } from '#lib/utils/duration.js';
  import { getChatContext } from './chatContext.svelte';

  let {
    id,
    src,
    name,
    sent = false,
    onerror,
  }: {
    id: string;
    src: string;
    name: string;
    sent?: boolean;
    onerror?: () => void;
  } = $props();

  const { audio } = getChatContext();

  let playerEl = $state<HTMLElement | null>(null);
  let ownDuration = $state(0);

  const track = $derived({ id, src, name });
  const active = $derived(audio.track?.id === id);
  const paused = $derived(!active || audio.paused);
  const currentTime = $derived(active ? audio.currentTime : 0);
  const duration = $derived(active && audio.known ? audio.duration : ownDuration);
  const known = $derived(Number.isFinite(duration) && duration > 0);
  const progress = $derived(known ? Math.min(1, currentTime / duration) : 0);
  const shown = $derived(paused && currentTime === 0 && known ? duration : currentTime);

  $effect(() => {
    if (!active || !playerEl) return;
    const io = new IntersectionObserver((entries) => {
      audio.inView = entries[entries.length - 1].isIntersecting;
    });
    io.observe(playerEl);
    return () => {
      io.disconnect();
      if (audio.track?.id === id) audio.inView = false;
    };
  });

  function seek(e: Event) {
    if (known) audio.seek(track, Number((e.currentTarget as HTMLInputElement).value));
  }
</script>

<div class={['player', { sent }]} bind:this={playerEl}>
  <!-- Only reads the length, or reports a missing file. The chat's shared player plays it. -->
  <audio {src} preload="metadata" bind:duration={ownDuration} {onerror}></audio>
  <button
    class="toggle"
    onclick={() => audio.toggle(track)}
    aria-label={paused ? t('chat.audio.play') : t('chat.audio.pause')}
  >
    {#if paused}
      <Play size={15} fill="currentColor" />
    {:else}
      <Pause size={15} fill="currentColor" />
    {/if}
  </button>
  <input
    class="seek"
    type="range"
    min="0"
    max={known ? duration : 1}
    step="any"
    value={currentTime}
    oninput={seek}
    disabled={!known}
    aria-label={t('chat.audio.seek')}
    style:--progress="{progress * 100}%"
  />
  <span class="time">{formatClockFromSeconds(shown)}</span>
</div>

<style>
  .player {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 260px;
    max-width: 100%;
    padding: 4px 4px 2px;
  }
  .toggle {
    width: 36px;
    height: 36px;
    flex-shrink: 0;
    border-radius: 50%;
    border: 0;
    background: var(--accent-solid);
    color: var(--on-accent);
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: background var(--transition);
  }
  .sent .toggle {
    background: rgba(255, 255, 255, 0.18);
  }
  @media (hover: hover) {
    .toggle:hover {
      background: var(--accent-solid-hover);
    }
    .sent .toggle:hover {
      background: rgba(255, 255, 255, 0.28);
    }
  }
  .seek {
    --fill: var(--accent);
    --rest: color-mix(in srgb, var(--text-muted) 35%, transparent);
    flex: 1;
    min-width: 0;
    height: 4px;
    margin: 0;
    border-radius: 2px;
    appearance: none;
    -webkit-appearance: none;
    background: linear-gradient(to right, var(--fill) var(--progress), var(--rest) var(--progress));
    cursor: pointer;
  }
  .sent .seek {
    --fill: var(--on-accent);
    --rest: rgba(255, 255, 255, 0.3);
  }
  .seek:disabled {
    cursor: default;
  }
  .seek::-webkit-slider-thumb {
    -webkit-appearance: none;
    width: 12px;
    height: 12px;
    border-radius: 50%;
    border: 0;
    background: var(--fill);
  }
  .seek::-moz-range-thumb {
    width: 12px;
    height: 12px;
    border-radius: 50%;
    border: 0;
    background: var(--fill);
  }
  .seek:disabled::-webkit-slider-thumb {
    visibility: hidden;
  }
  .time {
    min-width: 34px;
    text-align: right;
    font-size: var(--text-2xs);
    opacity: 0.72;
    font-variant-numeric: tabular-nums;
  }
</style>
