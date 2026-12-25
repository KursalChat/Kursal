<script lang="ts">
  import { onMount } from 'svelte';
  import {
    X,
    FolderOpen,
    Share,
    ChevronLeft,
    ChevronRight,
    Film,
    Check,
    Reply,
    Forward,
    MessageSquare,
    Trash2,
  } from '@lucide/svelte';
  import { formatFullTimestamp } from '#lib/utils/dateFormat.svelte.js';
  import { revealItemInDir } from '@tauri-apps/plugin-opener';
  import { t } from '#lib/i18n/index.js';
  import { notifyError } from '#lib/utils/errors.js';
  import { flash } from '#lib/utils/flash.svelte.js';
  import { exportToDevice } from '#lib/utils/file-transfer-paths.js';
  import { isMobile } from '#lib/api/window.js';
  import { layer } from '#lib/state/overlays.svelte.js';
  import { swipe, type SwipeRelease } from '#lib/utils/gestures.js';
  import { project } from '#lib/utils/motion.js';
  import { trapFocus } from '#lib/utils/focusTrap.js';
  import type { MediaItem } from './chatContext.svelte';

  interface Props {
    src: string;
    path: string;
    kind: 'image' | 'video';
    filename: string;
    items?: MediaItem[];
    index?: number;
    onSelect?: (i: number) => void;
    onClose: () => void;
    onPrev?: () => void;
    onNext?: () => void;
    hasPrev?: boolean;
    hasNext?: boolean;
    author?: string;
    timestamp?: number;
    onReply?: () => void;
    onForward?: () => void;
    onJump?: () => void;
    onDelete?: () => void;
  }

  let {
    src,
    path,
    kind,
    filename,
    items = [],
    index = -1,
    onSelect = () => {},
    onClose,
    onPrev,
    onNext,
    hasPrev = false,
    hasNext = false,
    author,
    timestamp,
    onReply,
    onForward,
    onJump,
    onDelete,
  }: Props = $props();

  let viewerEl = $state<HTMLElement | null>(null);

  // Keep the active thumbnail centered in the filmstrip as navigation moves.
  let stripEl = $state<HTMLElement | null>(null);
  $effect(() => {
    index;
    const active = stripEl?.querySelector('[data-active="true"]') as HTMLElement | null;
    active?.scrollIntoView({ inline: 'center', block: 'nearest', behavior: 'smooth' });
  });

  // WebKit shares one decoded GIF per URL and freezes the chat copy when this
  // viewer closes; the query marker forces a separate resource.
  const isGif = $derived(/\.gif$/i.test(filename));
  const displaySrc = $derived(isGif ? `${src}${src.includes('?') ? '&' : '?'}mv=1` : src);

  const MAX_SCALE = 5;
  const TAP_ZOOM = 2.5;

  let scale = $state(1);
  let tx = $state(0);
  let ty = $state(0);
  let imgEl = $state<HTMLImageElement | null>(null);
  let stageEl = $state<HTMLElement | null>(null);
  let dragging = false;
  let dragStart = { x: 0, y: 0, tx: 0, ty: 0 };
  // Active touch/pen/mouse pointers, keyed by pointerId: drives pinch-zoom.
  const pointers = new Map<number, { x: number; y: number }>();
  let pinchStart: {
    dist: number;
    scale: number;
    mx: number;
    my: number;
    tx: number;
    ty: number;
  } | null = null;
  // Measured before the first zoom step, while the image is still untransformed.
  let base: { cx: number; cy: number; w: number; h: number } | null = null;

  function reset() {
    scale = 1;
    tx = 0;
    ty = 0;
    pointers.clear();
    pinchStart = null;
    base = null;
  }

  // Reset zoom/pan whenever the displayed media changes.
  $effect(() => {
    src;
    reset();
  });

  function measureBase() {
    if (base || !imgEl) return base;
    const r = imgEl.getBoundingClientRect();
    base = { cx: r.left + r.width / 2, cy: r.top + r.height / 2, w: r.width, h: r.height };
    return base;
  }

  function clampAxis(t: number, center: number, size: number, lo: number, hi: number): number {
    if (size <= hi - lo) return 0;
    const half = size / 2;
    return Math.min(lo - center + half, Math.max(hi - center - half, t));
  }

  function place(s: number, x: number, y: number) {
    const stage = stageEl?.getBoundingClientRect();
    scale = s;
    if (!base || !stage || s <= 1) {
      tx = 0;
      ty = 0;
      return;
    }
    tx = clampAxis(x, base.cx, base.w * s, stage.left, stage.right);
    ty = clampAxis(y, base.cy, base.h * s, stage.top, stage.bottom);
  }

  function zoomAround(next: number, x: number, y: number) {
    const b = measureBase();
    if (!b) return;
    const s = Math.min(MAX_SCALE, Math.max(1, next));
    const k = s / scale;
    place(s, x - b.cx - (x - b.cx - tx) * k, y - b.cy - (y - b.cy - ty) * k);
  }

  function onWheel(e: WheelEvent) {
    if (kind !== 'image') return;
    e.preventDefault();
    zoomAround(scale - e.deltaY * 0.0015 * scale, e.clientX, e.clientY);
  }
  function onDblClick(e: MouseEvent) {
    if (kind !== 'image') return;
    if (scale > 1) reset();
    else zoomAround(TAP_ZOOM, e.clientX, e.clientY);
  }
  function startPan(x: number, y: number) {
    dragging = true;
    dragStart = { x, y, tx, ty };
  }
  function onPointerDown(e: PointerEvent) {
    if (kind !== 'image') return;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
    if (pointers.size === 2) {
      const [a, b] = [...pointers.values()];
      measureBase();
      pinchStart = {
        dist: Math.hypot(a.x - b.x, a.y - b.y),
        scale,
        mx: (a.x + b.x) / 2,
        my: (a.y + b.y) / 2,
        tx,
        ty,
      };
      dragging = false;
    } else if (pointers.size === 1 && scale > 1) {
      startPan(e.clientX, e.clientY);
    }
  }
  function onPointerMove(e: PointerEvent) {
    if (!pointers.has(e.pointerId)) return;
    pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
    if (pinchStart && base && pointers.size === 2) {
      const [a, b] = [...pointers.values()];
      const p = pinchStart;
      const dist = Math.hypot(a.x - b.x, a.y - b.y);
      const s = Math.min(MAX_SCALE, Math.max(1, (p.scale * dist) / p.dist));
      const k = s / p.scale;
      // The point that sat under the fingers at pinch start follows their midpoint.
      place(
        s,
        (a.x + b.x) / 2 - base.cx - (p.mx - base.cx - p.tx) * k,
        (a.y + b.y) / 2 - base.cy - (p.my - base.cy - p.ty) * k
      );
      return;
    }
    if (dragging) {
      place(
        scale,
        dragStart.tx + (e.clientX - dragStart.x),
        dragStart.ty + (e.clientY - dragStart.y)
      );
    }
  }
  function onPointerUp(e: PointerEvent) {
    pointers.delete(e.pointerId);
    if (pointers.size < 2) pinchStart = null;
    if (pointers.size === 0) {
      dragging = false;
    } else if (pointers.size === 1 && scale > 1) {
      const [p] = [...pointers.values()];
      startPan(p.x, p.y);
    }
  }

  // Unzoomed, the picture follows the finger: down (or up) to dismiss, sideways
  // to the neighbouring item. Momentum counts, so a flick goes as far as a drag.
  const DISMISS_AT = 160;
  const STEP_AT = 80;
  let pullY = $state(0);
  let slideX = $state(0);
  let following = $state(false);
  const pullFade = $derived(Math.min(1, Math.abs(pullY) / 400));

  function onPullEnd({ dy, vy }: SwipeRelease) {
    following = false;
    if (Math.abs(dy + project(vy) * 0.2) > DISMISS_AT) {
      onClose();
      return;
    }
    pullY = 0;
  }

  function onSlideMove({ dx }: { dx: number }) {
    following = true;
    const blocked = (dx > 0 && !hasPrev) || (dx < 0 && !hasNext);
    slideX = blocked ? dx / 4 : dx;
  }

  function onSlideEnd({ dx, vx }: SwipeRelease) {
    following = false;
    slideX = 0;
    const travel = dx + project(vx) * 0.2;
    if (travel < -STEP_AT && hasNext) onNext?.();
    else if (travel > STEP_AT && hasPrev) onPrev?.();
  }

  function handleKey(e: KeyboardEvent) {
    if (e.key === 'ArrowLeft' && hasPrev) onPrev?.();
    else if (e.key === 'ArrowRight' && hasNext) onNext?.();
  }

  async function reveal() {
    try {
      await revealItemInDir(path);
    } catch (e) {
      notifyError(e, 'chat.bubble.errorRevealFile');
    }
  }

  const exported = flash();

  async function saveToDevice() {
    try {
      const saved = await exportToDevice(path, filename);
      if (saved) exported.trigger();
    } catch (e) {
      notifyError(e, 'chat.conversation.errorExportFile');
    }
  }

  onMount(() => {
    viewerEl?.focus();
    window.addEventListener('keydown', handleKey);
    window.addEventListener('resize', reset);
    return () => {
      window.removeEventListener('keydown', handleKey);
      window.removeEventListener('resize', reset);
    };
  });
</script>

{#snippet action(Icon: typeof Reply, label: string, run: () => void)}
  <button class="iconbtn" onclick={run} title={label} aria-label={label}>
    <Icon size={16} />
  </button>
{/snippet}

<!-- svelte-ignore a11y_click_events_have_key_events -->
<div
  class="viewer"
  role="dialog"
  aria-modal="true"
  aria-label={filename}
  onclick={onClose}
  tabindex="-1"
  style:background-color={pullFade ? `rgba(0, 0, 0, ${0.82 * (1 - pullFade)})` : null}
  bind:this={viewerEl}
  {@attach layer(() => ({ onClose }))}
  {@attach trapFocus()}
>
  <div class="topbar" onclick={(e) => e.stopPropagation()} role="presentation">
    {#if author}
      <div class="info" title={filename}>
        <span class="author">{author}</span>
        {#if timestamp}<span class="when">{formatFullTimestamp(timestamp)}</span>{/if}
      </div>
    {:else}
      <span class="title" title={filename}>{filename}</span>
    {/if}
    <div class="actions">
      {#if onReply}
        {@render action(Reply, t('chat.bubble.actionReply'), onReply)}
      {/if}
      {#if onForward}
        {@render action(Forward, t('chat.bubble.actionForward'), onForward)}
      {/if}
      {#if onJump}
        {@render action(MessageSquare, t('chat.media.showInChat'), onJump)}
      {/if}
      {#if onDelete}
        {@render action(Trash2, t('chat.bubble.actionDelete'), onDelete)}
      {/if}
      {#if isMobile}
        <button
          class={['iconbtn', { confirmed: exported.active }]}
          onclick={saveToDevice}
          title={t('chat.bubble.saveToDevice')}
          aria-label={exported.active ? t('common.savedToDevice') : t('chat.bubble.saveToDevice')}
        >
          {#if exported.active}
            <Check size={16} />
          {:else}
            <Share size={16} />
          {/if}
        </button>
      {:else}
        <button
          class="iconbtn"
          onclick={reveal}
          title={t('chat.bubble.showInFolder')}
          aria-label={t('chat.bubble.showInFolder')}
        >
          <FolderOpen size={16} />
        </button>
      {/if}
      <button
        class="iconbtn"
        onclick={onClose}
        title={t('common.close')}
        aria-label={t('common.close')}
      >
        <X size={18} />
      </button>
    </div>
  </div>

  {#if hasPrev}
    <button
      class="nav-arrow left"
      onclick={(e) => {
        e.stopPropagation();
        onPrev?.();
      }}
      aria-label={t('chat.media.previous')}
    >
      <ChevronLeft size={26} />
    </button>
  {/if}
  {#if hasNext}
    <button
      class="nav-arrow right"
      onclick={(e) => {
        e.stopPropagation();
        onNext?.();
      }}
      aria-label={t('chat.media.next')}
    >
      <ChevronRight size={26} />
    </button>
  {/if}

  <div
    class={['stage', { following }]}
    bind:this={stageEl}
    style:transform={
      pullY || slideX ? `translate(${slideX}px, ${pullY}px) scale(${1 - pullFade * 0.15})` : null
    }
    onclick={(e) => e.stopPropagation()}
    role="presentation"
    {@attach swipe(() => ({
      axis: 'y',
      enabled: scale === 1,
      onMove: ({ dy }) => {
        following = true;
        pullY = dy;
      },
      onEnd: onPullEnd,
    }))}
  >
    {#if kind === 'image'}
      <img
        {@attach swipe(() => ({
          axis: 'x',
          enabled: scale === 1 && items.length > 1,
          onMove: onSlideMove,
          onEnd: onSlideEnd,
        }))}
        bind:this={imgEl}
        class={['media', { zoomed: scale > 1 }]}
        src={displaySrc}
        alt={filename}
        style="transform: translate({tx}px, {ty}px) scale({scale});"
        onwheel={onWheel}
        ondblclick={onDblClick}
        onpointerdown={onPointerDown}
        onpointermove={onPointerMove}
        onpointerup={onPointerUp}
        onpointercancel={onPointerUp}
        draggable="false"
      />
    {:else}
      <!-- svelte-ignore a11y_media_has_caption -->
      <!-- svelte-ignore a11y_autoplay -->
      <video class="media" {src} controls autoplay></video>
    {/if}
  </div>

  {#if items.length > 1}
    <div
      class="filmstrip"
      bind:this={stripEl}
      onclick={(e) => e.stopPropagation()}
      role="presentation"
    >
      {#each items as it, i (it.msg.id)}
        <button
          class={['thumb', { active: i === index }]}
          data-active={i === index}
          aria-current={i === index}
          onclick={() => onSelect(i)}
          title={it.filename}
          aria-label={it.filename}
        >
          {#if it.kind === 'image'}
            <img src={it.src} alt={it.filename} loading="lazy" decoding="async" draggable="false" />
          {:else}
            <span class="thumb-vid"><Film size={16} /></span>
          {/if}
        </button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .viewer {
    position: fixed;
    inset: 0;
    z-index: 400;
    background: rgba(0, 0, 0, 0.82);
    backdrop-filter: blur(6px);
    -webkit-backdrop-filter: blur(6px);
    display: flex;
    flex-direction: column;
    animation: fadeIn 0.15s ease;
  }
  .topbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: calc(10px + var(--safe-top)) calc(14px + var(--safe-right)) 10px
      calc(14px + var(--safe-left));
    color: var(--on-media);
    flex-shrink: 0;
    z-index: 2;
  }
  .title {
    font-size: var(--text-sm);
    color: rgba(255, 255, 255, 0.85);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 60vw;
  }
  .info {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
  }
  .author,
  .when {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .author {
    font-size: var(--text-sm);
    font-weight: 600;
    color: rgba(255, 255, 255, 0.92);
  }
  .when {
    font-size: var(--text-xs);
    color: rgba(255, 255, 255, 0.6);
  }
  .actions {
    display: flex;
    gap: 6px;
    flex-shrink: 0;
  }
  .iconbtn {
    width: 34px;
    height: 34px;
    border-radius: 50%;
    background: rgba(255, 255, 255, 0.12);
    color: var(--on-media);
    display: flex;
    align-items: center;
    justify-content: center;
    transition: background 0.12s ease;
  }
  @media (hover: hover) {
    .iconbtn:hover {
      background: rgba(255, 255, 255, 0.22);
    }
  }
  .iconbtn.confirmed {
    background: var(--success);
  }

  .nav-arrow {
    position: absolute;
    top: 50%;
    transform: translateY(-50%);
    width: 44px;
    height: 44px;
    border-radius: 50%;
    background: rgba(255, 255, 255, 0.12);
    color: var(--on-media);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 2;
    transition: background 0.12s ease;
  }
  @media (hover: hover) {
    .nav-arrow:hover {
      background: rgba(255, 255, 255, 0.22);
    }
  }
  .nav-arrow.left {
    left: 16px;
  }
  .nav-arrow.right {
    right: 16px;
  }

  .stage {
    flex: 1;
    min-height: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 8px 16px 24px;
    overflow: hidden;
    transition: transform var(--dur-base) var(--ease-spring);
  }
  .stage.following {
    transition: none;
  }
  .media {
    max-width: 100%;
    max-height: 100%;
    object-fit: contain;
    border-radius: 8px;
    box-shadow: 0 20px 60px rgba(0, 0, 0, 0.6);
    background: var(--media-bg);
    will-change: transform;
    user-select: none;
    -webkit-user-select: none;
  }
  img.media {
    touch-action: none;
  }
  img.media.zoomed {
    cursor: grab;
    border-radius: 0;
  }
  img.media.zoomed:active {
    cursor: grabbing;
  }

  .filmstrip {
    flex-shrink: 0;
    display: flex;
    gap: 6px;
    align-items: center;
    justify-content: safe center;
    overflow-x: auto;
    overflow-y: hidden;
    padding: 8px calc(14px + var(--safe-right)) calc(10px + var(--safe-bottom))
      calc(14px + var(--safe-left));
    scrollbar-width: none;
    z-index: 2;
  }
  .filmstrip::-webkit-scrollbar {
    display: none;
  }
  .thumb {
    flex-shrink: 0;
    width: 46px;
    height: 46px;
    border-radius: 8px;
    overflow: hidden;
    padding: 0;
    background: rgba(255, 255, 255, 0.08);
    border: 2px solid transparent;
    opacity: 0.55;
    cursor: pointer;
    transition:
      opacity 0.14s ease,
      border-color 0.14s ease,
      transform 0.14s ease;
  }
  @media (hover: hover) {
    .thumb:hover {
      opacity: 0.85;
    }
  }
  .thumb.active {
    opacity: 1;
    border-color: var(--on-media);
    transform: translateY(-2px);
  }
  .thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
    user-select: none;
    -webkit-user-select: none;
  }
  .thumb-vid {
    width: 100%;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    color: rgba(255, 255, 255, 0.7);
  }
</style>
