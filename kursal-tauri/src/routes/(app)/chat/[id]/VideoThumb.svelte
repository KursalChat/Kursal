<script lang="ts">
  import { Play } from '@lucide/svelte';
  import { t } from '#lib/i18n/index.js';
  import { formatClockFromSeconds } from '#lib/utils/duration.js';
  import { fitMediaBox } from './chat-utils';

  let {
    src,
    width,
    height,
    filename,
    onopen,
    onready,
    onerror,
  }: {
    src: string;
    width?: number | null;
    height?: number | null;
    filename: string;
    onopen: () => void;
    onready: () => void;
    onerror: () => void;
  } = $props();

  let natural = $state<{ w: number; h: number } | null>(null);
  let duration = $state<number | null>(null);
  let shown = $state(false);

  const box = $derived(fitMediaBox(width ?? natural?.w, height ?? natural?.h));

  function onMetadata(e: Event) {
    const video = e.currentTarget as HTMLVideoElement;
    if (video.videoWidth && video.videoHeight) {
      natural = { w: video.videoWidth, h: video.videoHeight };
    }
    duration = Number.isFinite(video.duration) ? video.duration : null;
    onready();
  }
</script>

<button
  class="video-thumb"
  style:width={box ? `${box.width}px` : null}
  style:aspect-ratio={box?.ratio}
  aria-label={t('chat.media.playVideo', { name: filename })}
  onclick={onopen}
>
  <!-- The #t fragment makes the webview seek to and paint a first frame. -->
  <video
    class={{ shown }}
    src="{src}#t=0.1"
    preload="metadata"
    muted
    playsinline
    tabindex="-1"
    aria-hidden="true"
    onloadedmetadata={onMetadata}
    onloadeddata={() => (shown = true)}
    {onerror}
  ></video>
  <span class="play" aria-hidden="true"><Play size={20} fill="currentColor" /></span>
  {#if duration !== null}
    <span class="duration">{formatClockFromSeconds(duration)}</span>
  {/if}
</button>

<style>
  .video-thumb {
    position: relative;
    display: block;
    width: min(320px, 100%);
    aspect-ratio: 16 / 9;
    max-width: 100%;
    padding: 0;
    border: 0;
    border-radius: var(--radius-sm);
    overflow: hidden;
    line-height: 0;
    background: var(--media-bg);
    cursor: pointer;
  }
  video {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
    pointer-events: none;
    opacity: 0;
    transition: opacity var(--dur-base) ease;
  }
  video.shown {
    opacity: 1;
  }
  .play {
    position: absolute;
    inset: 0;
    margin: auto;
    display: grid;
    place-items: center;
    width: 46px;
    height: 46px;
    padding-left: 3px;
    border-radius: 50%;
    color: #fff;
    background: rgb(0 0 0 / 0.5);
    backdrop-filter: blur(6px);
    -webkit-backdrop-filter: blur(6px);
    transition: transform 140ms ease;
  }
  .video-thumb:active .play {
    transform: scale(0.94);
  }
  @media (hover: hover) {
    .video-thumb:hover .play {
      background: rgb(0 0 0 / 0.65);
    }
  }
  .duration {
    position: absolute;
    left: 6px;
    bottom: 6px;
    padding: 2px 6px;
    border-radius: 999px;
    font-size: var(--text-2xs);
    font-variant-numeric: tabular-nums;
    line-height: 1.4;
    color: #fff;
    background: rgb(0 0 0 / 0.55);
  }
</style>
