<script lang="ts">
  import { Reply, Pin, Clock, CloudDownload, Check, CircleAlert, History } from '@lucide/svelte';
  import { fade } from 'svelte/transition';
  import { t } from '#lib/i18n/index.js';
  import { messagesState } from '#lib/state/messages.svelte.js';
  import { messageErrors } from '#lib/state/messageErrors.svelte.js';
  import { prefsState } from '#lib/state/prefs.svelte.js';
  import { viewport } from '#lib/state/viewport.svelte.js';
  import { longPress, swipe, type SwipeMove, type SwipeRelease } from '#lib/utils/gestures.js';
  import { impact, select } from '#lib/utils/haptics.js';
  import { formatTime } from '#lib/utils/dateFormat.svelte.js';
  import type { MessageResponse } from '#lib/types.js';
  import BubbleBody from './BubbleBody.svelte';
  import BubbleMeta from './BubbleMeta.svelte';
  import BubbleReactions from './BubbleReactions.svelte';
  import BubbleToolbar from './BubbleToolbar.svelte';
  import BubbleInlineActions from './BubbleInlineActions.svelte';
  import ReplyQuote from './ReplyQuote.svelte';
  import { receivedLabel, isMessageActionable } from './chat-utils';
  import { getChatContext } from './chatContext.svelte';
  import { toggleReaction } from './messageOps';

  let {
    msg,
    layout,
    isFirst,
    isLast,
  }: {
    msg: MessageResponse;
    layout: 'bubble' | 'flat';
    isFirst: boolean;
    isLast: boolean;
  } = $props();

  const chat = getChatContext();
  const { ui, composer, scroll } = chat;

  const touch = $derived(viewport.touch);
  const syncPending = $derived(messagesState.isPendingSync(msg.contactId, msg.id));
  const syncPendingDelete = $derived(messagesState.isPendingSyncDelete(msg.contactId, msg.id));
  const animateIn = $derived(msg.timestamp >= ui.openedAt);
  const hovered = $derived(ui.hoveredId === msg.id);
  const emojiOpen = $derived(ui.emoji?.msgId === msg.id);
  const menuOpen = $derived(ui.menu?.msgId === msg.id);
  const flashed = $derived(chat.flash.has(msg.id));
  const error = $derived(messageErrors.get(msg.id));

  let rowEl = $state<HTMLElement | null>(null);
  let bubbleEl = $state<HTMLElement | null>(null);

  // In-flight and undelivered messages have nothing actionable yet.
  const actionsAvailable = $derived(isMessageActionable(msg.status));

  function hoverIn() {
    if (layout !== 'flat') ui.hoveredId = msg.id;
  }

  function hoverOut() {
    if (layout !== 'flat') ui.hoveredId = null;
  }

  // A touch device fires its own contextmenu after the long press already opened the menu.
  function handleContextMenu(e: MouseEvent) {
    if (!actionsAvailable) return;
    e.preventDefault();
    if (touch && ui.menu) return;
    clearRowSelection();
    ui.openMenu(msg, { x: e.clientX, y: e.clientY });
  }

  // Fallback for engines that select before the press default is dropped.
  function clearRowSelection() {
    const sel = window.getSelection();
    if (!sel || sel.isCollapsed) return;
    if (sel.anchorNode && rowEl?.contains(sel.anchorNode)) sel.removeAllRanges();
  }

  // WebKit selects the word under the cursor on right press; the contextmenu
  // event fires too late to undo it, so the press default is dropped instead.
  function suppressRightPress(e: MouseEvent) {
    if (e.button === 2 || (e.button === 0 && e.ctrlKey)) e.preventDefault();
  }

  // Bubbles are swiped inward, away from the edge they hang off: sent bubbles
  // sit right so they travel left. Flat layout keeps the single rightward direction.
  const swipeDir = $derived(layout !== 'flat' && msg.direction === 'sent' ? -1 : 1);
  const SWIPE_MAX = 80;
  const SWIPE_COMMIT = 60;
  let swipeDx = $state(0);

  function onSwipeMove({ dx, dy }: SwipeMove) {
    const travel = dx * swipeDir;
    const next = travel > 0 && Math.abs(dy) < 30 ? Math.min(travel, SWIPE_MAX) * swipeDir : 0;
    if (Math.abs(next) >= SWIPE_COMMIT !== Math.abs(swipeDx) >= SWIPE_COMMIT) void select();
    swipeDx = next;
  }

  // A quick flick commits early, so replying never needs the full drag. A drag
  // past the threshold already buzzed on the way.
  function onSwipeEnd({ vx }: SwipeRelease) {
    const travel = swipeDx * swipeDir;
    swipeDx = 0;
    if (travel >= SWIPE_COMMIT || (travel > 24 && vx * swipeDir > 0.5)) {
      if (travel < SWIPE_COMMIT) void impact('medium');
      composer.startReply(msg);
    }
  }

  const TAP_SLOP = 10;
  let lastTap = 0;
  let tapStart: Touch | null = null;

  function canReact() {
    return msg.status !== 'sending' && msg.status !== 'failed' && msg.status !== 'queued';
  }

  function onBubbleTouchStart(e: TouchEvent) {
    tapStart = e.touches.length === 1 ? e.touches[0] : null;
  }

  function isTap(e: TouchEvent): boolean {
    const end = e.changedTouches[0];
    if (!tapStart || !end) return false;
    if ((e.target as Element).closest('a, button, .spoiler')) return false;
    return Math.hypot(end.clientX - tapStart.clientX, end.clientY - tapStart.clientY) < TAP_SLOP;
  }

  function onBubbleTouchEnd(e: TouchEvent) {
    const { enabled, emoji } = prefsState.doubleTap;
    if (!touch || !enabled || msg.fileDetails) return;
    if (!isTap(e)) {
      lastTap = 0;
      return;
    }
    const now = Date.now();
    if (now - lastTap < 300 && canReact()) {
      void toggleReaction(msg, emoji);
      lastTap = 0;
    } else {
      lastTap = now;
    }
  }

  function onBubbleKeydown(e: KeyboardEvent) {
    // Links and buttons inside the bubble answer Enter themselves.
    if (e.key !== 'Enter' || e.target !== e.currentTarget || !actionsAvailable) return;
    e.preventDefault();
    openMenuAtBubble();
  }

  function openMenuAtBubble() {
    const r = bubbleEl?.getBoundingClientRect();
    if (!r) return;
    ui.openMenu(msg, {
      x: msg.direction === 'sent' ? r.right : r.left,
      y: r.bottom,
      flipY: r.top,
      align: msg.direction === 'sent' ? 'end' : 'start',
    });
  }

  const receivedAt = $derived(receivedLabel(msg));

  // Unfinished sends keep their status icon, not only the group's last message.
  const showMetaAlways = $derived(
    msg.direction === 'sent' &&
      (msg.status === 'sending' ||
        msg.status === 'queued' ||
        msg.status === 'queued_in_dht' ||
        msg.status === 'failed')
  );

  let fullBleed = $state(false);
  const media = $derived(!!msg.fileDetails && fullBleed);
  const viaOffline = $derived(msg.direction === 'received' && msg.viaOffline);
  const metaVariant = $derived(
    media && !viaOffline ? 'overlay' : msg.fileDetails ? 'inline' : 'corner'
  );

  const showMeta = $derived(layout !== 'flat' && (isLast || showMetaAlways || !!receivedAt));
  // A CSS string the spacer renders invisibly, so it is exactly as wide as the time.
  const metaText = $derived(
    showMeta && !msg.fileDetails ? JSON.stringify(formatTime(msg.timestamp)) : null
  );
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div
  class={['msg-row', msg.direction, { first: isFirst, last: isLast, hovered }]}
  bind:this={rowEl}
  role="group"
  data-layout={layout}
  data-msg-id={msg.id}
  onmouseenter={hoverIn}
  onmouseleave={hoverOut}
  onfocusin={hoverIn}
  onfocusout={(e) => {
    if (!(e.currentTarget as HTMLElement).contains(e.relatedTarget as Node)) hoverOut();
  }}
  onmousedown={suppressRightPress}
  oncontextmenu={handleContextMenu}
  {@attach swipe(() => ({
    enabled: touch && actionsAvailable,
    onMove: onSwipeMove,
    onEnd: onSwipeEnd,
  }))}
  {@attach longPress(() => ({
    enabled: touch && msg.status !== 'sending' && msg.status !== 'failed',
    onPress: (at) => ui.openMenu(msg, at),
  }))}
>
  {#if swipeDx !== 0}
    {const reach = $derived(Math.min(Math.abs(swipeDx) / SWIPE_COMMIT, 1))}
    <div
      class={['swipe-reply-indicator', { armed: reach === 1 }]}
      style="opacity: {reach}; scale: {0.6 + reach * 0.4};"
    >
      <Reply size={16} />
    </div>
  {/if}

  {#if msg.replyTo}
    <button
      class={['reply-ref', { sent: msg.direction === 'sent' }]}
      onclick={() => msg.replyTo && void scroll.jumpToMessage(msg.replyTo)}
      style="transform: translateX({swipeDx}px); transition: {swipeDx !== 0
        ? 'none'
        : 'transform var(--dur-base) var(--ease-spring)'};"
    >
      <ReplyQuote {msg} />
    </button>
  {/if}

  <div class={['bubble-row', { sent: msg.direction === 'sent' }]}>
    <div class={['bubble-anchor', { sent: msg.direction === 'sent' }]}>
      <!-- A button here would hide the links and players inside from screen readers. -->
      <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
      <div
        bind:this={bubbleEl}
        class={[
          'bubble',
          {
            'animate-in': animateIn,
            sent: msg.direction === 'sent',
            'has-file': msg.fileDetails,
            media,
            failed: msg.status === 'failed',
            queued: msg.status === 'queued' || msg.status === 'queued_in_dht',
            'in-dht': msg.status === 'queued_in_dht',
            sending: msg.status === 'sending',
            'has-reply': msg.replyTo,
            'sync-deleting': syncPendingDelete,
            'meta-end': metaText !== null,
            'via-offline': viaOffline,
          },
        ]}
        role="group"
        tabindex="0"
        style="transform: translateX({swipeDx}px); transition: {swipeDx !== 0
          ? 'none'
          : 'transform var(--dur-base) var(--ease-spring), scale var(--dur-base) var(--ease-spring), background 0.15s ease'};"
        style:--meta-text={metaText}
        onkeydown={onBubbleKeydown}
        ontouchstart={onBubbleTouchStart}
        ontouchend={onBubbleTouchEnd}
      >
        {#if syncPending}
          <span
            class={['sync-flag', { deleting: syncPendingDelete }]}
            title={
              syncPendingDelete ? t('chat.bubble.pendingDeleteSync') : t('chat.bubble.pendingSync')
            }
          >
            <Clock size={10} />
          </span>
        {/if}
        {#if msg.pinned}
          <span class="pin-flag" title={t('chat.bubble.pinnedLabel')}><Pin size={10} /></span>
        {/if}
        <BubbleBody {msg} selectable={!touch} bind:fullBleed />

        {#if viaOffline}
          <span class="offline-recv" title={t('chat.bubble.deliveredOfflineHint')}>
            <CloudDownload size={11} />
            {t('chat.bubble.deliveredOffline')}
          </span>
        {/if}

        {#if showMeta}
          <BubbleMeta {msg} variant={metaVariant} />
        {/if}
      </div>

      {#if touch && actionsAvailable}
        <button class="sr-only" tabindex="-1" onclick={openMenuAtBubble}>
          {t('chat.bubble.actionMore')}
        </button>
      {/if}

      <BubbleReactions {msg} disabled={!canReact()} />

      {#if error}
        <span class="msg-error" role="alert" transition:fade={{ duration: 150 }}>
          <CircleAlert size={11} />
          {error}
        </span>
      {/if}

      {#if receivedAt && layout !== 'flat'}
        <span
          class="msg-received-at"
          aria-label={t('chat.bubble.receivedAtLabel', { time: receivedAt })}
        >
          <History size={10} />
          {receivedAt}
        </span>
      {/if}
      {#if !touch && (hovered || emojiOpen || menuOpen) && actionsAvailable}
        <BubbleToolbar {msg} {emojiOpen} {menuOpen} showTime={layout !== 'flat' && !showMeta} />
      {/if}
    </div>
    {#if
      msg.direction === 'sent' &&
      (msg.status === 'queued' || msg.status === 'failed') &&
      (touch || hovered || menuOpen)
    }
      <BubbleInlineActions {msg} />
    {/if}
    {#if flashed}
      <span
        class={['action-confirm', { sent: msg.direction === 'sent' }]}
        role="status"
        transition:fade={{ duration: 120 }}
      >
        <Check size={13} />
      </span>
    {/if}
  </div>
</div>

<style>
  .msg-row {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    transition: background 0.3s ease;
    border-radius: var(--radius-md);
    padding: 1px 0;
    touch-action: pan-y;
  }
  .msg-row.sent {
    align-items: flex-end;
  }
  .msg-row:global([data-flash]) {
    background: var(--accent-dim);
  }

  /* Confirms an action sheet command (copy, save to device) that closed its own
     menu. Anchored to .msg-row on the side away from the bubble tail so it never
     covers text and never reflows the list. */
  .action-confirm {
    position: absolute;
    top: 50%;
    right: 8px;
    transform: translateY(-50%);
    z-index: 100;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    border-radius: 50%;
    background: var(--surface);
    border: 1px solid var(--border-light);
    color: var(--success);
    box-shadow: 0 4px 12px rgba(0, 0, 0, 0.14);
  }
  .action-confirm.sent {
    right: auto;
    left: 8px;
  }

  .swipe-reply-indicator {
    position: absolute;
    left: 4px;
    top: 50%;
    transform: translateY(-50%);
    width: 28px;
    height: 28px;
    border-radius: var(--radius-sm);
    background: var(--accent-solid);
    color: var(--on-accent);
    display: flex;
    align-items: center;
    justify-content: center;
    pointer-events: none;
    z-index: 2;
  }
  .msg-row.sent .swipe-reply-indicator {
    left: auto;
    right: 4px;
  }
  .swipe-reply-indicator.armed {
    transition: scale var(--dur-fast) var(--ease-spring);
  }

  /* Set by the longPress action while a press is held: the bubble sinks under
   * the finger, then springs back as the menu opens. */
  .msg-row:global([data-pressing]) .bubble {
    scale: 0.96;
    transition:
      scale 380ms var(--ease-out),
      background 0.15s ease !important;
  }

  .bubble {
    --r-big: var(--radius-bubble);
    --r-sm: var(--radius-bubble-tight);
    background: var(--bubble-bg);
    color: var(--text-primary);
    padding: 9px 14px;
    font-size: 14.5px;
    line-height: 1.55;
    width: fit-content;
    max-width: 100%;
    word-break: break-word;
    display: flex;
    flex-direction: column;
    gap: 3px;
    position: relative;
    transition:
      transform 0.18s ease,
      background 0.15s ease,
      box-shadow 0.18s ease;
    border-radius: var(--r-big);
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.04);
  }
  .bubble.animate-in {
    animation: bubble-in 220ms cubic-bezier(0.22, 1, 0.36, 1);
  }
  :global([data-theme='light']) .bubble {
    box-shadow: 0 1px 2px rgba(15, 23, 42, 0.05);
  }
  @keyframes bubble-in {
    from {
      transform: scale(0.94) translateY(4px);
      opacity: 0;
    }
    to {
      transform: scale(1) translateY(0);
      opacity: 1;
    }
  }

  /* Grouping pinch: only between adjacent same-author bubbles */
  .msg-row.received:not(.first) .bubble {
    border-top-left-radius: var(--r-sm);
  }
  .msg-row.received:not(.last) .bubble {
    border-bottom-left-radius: var(--r-sm);
  }
  .msg-row.sent:not(.first) .bubble {
    border-top-right-radius: var(--r-sm);
  }
  .msg-row.sent:not(.last) .bubble {
    border-bottom-right-radius: var(--r-sm);
  }

  .bubble.sent {
    background: var(--bubble-sent);
    color: var(--on-accent);
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.06);
  }

  /* Invisible copy of the time at the end of the last line, as wide as the
     BubbleMeta pinned in the corner. Code blocks get room below instead. */
  .bubble.meta-end {
    --meta-pad: 10px;
  }
  .bubble.meta-end.sent {
    --meta-pad: 26px;
  }
  .bubble.meta-end:not(.via-offline) :global(.msg-body > :last-child:not(pre)::after),
  .bubble.meta-end .offline-recv::after {
    content: var(--meta-text);
    display: inline-block;
    padding-left: var(--meta-pad);
    font-size: 10.5px;
    font-weight: 400;
    font-style: normal;
    line-height: 1;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    visibility: hidden;
  }
  .bubble.meta-end :global(.msg-body > pre:last-child) {
    margin-bottom: 14px;
  }

  .pin-flag {
    position: absolute;
    top: -7px;
    right: -6px;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: var(--bg-secondary);
    color: var(--accent);
    border: 1px solid var(--accent-dim);
    display: flex;
    align-items: center;
    justify-content: center;
    box-shadow: 0 1px 4px rgba(0, 0, 0, 0.35);
    z-index: 3;
  }
  .msg-row.received .pin-flag {
    right: auto;
    left: -6px;
  }
  @media (prefers-reduced-motion: no-preference) {
    .pin-flag {
      animation: pin-flag-in 200ms cubic-bezier(0.22, 1, 0.36, 1);
    }
  }
  @keyframes pin-flag-in {
    from {
      opacity: 0;
      transform: scale(0.4);
    }
  }

  .sync-flag {
    position: absolute;
    top: -7px;
    left: -6px;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: var(--bg-secondary);
    color: var(--text-muted);
    border: 1px solid var(--border);
    display: flex;
    align-items: center;
    justify-content: center;
    box-shadow: 0 1px 4px rgba(0, 0, 0, 0.35);
    z-index: 3;
  }
  .msg-row.received .sync-flag {
    left: auto;
    right: -6px;
  }
  .sync-flag.deleting {
    color: var(--danger);
  }
  .bubble.sync-deleting {
    opacity: 0.55;
  }
  .bubble.sync-deleting :global(.msg-content) {
    text-decoration: line-through;
    text-decoration-color: var(--text-muted);
  }

  .bubble.sending {
    opacity: 0.78;
  }
  .bubble.sending::after {
    content: '';
    position: absolute;
    inset: 0;
    border-radius: inherit;
    background: linear-gradient(90deg, transparent, rgba(255, 255, 255, 0.12), transparent);
    background-size: 200% 100%;
    animation: shimmer 1.4s linear infinite;
    pointer-events: none;
  }
  @keyframes shimmer {
    from {
      background-position: 200% 0;
    }
    to {
      background-position: -200% 0;
    }
  }
  .bubble.failed {
    background: var(--danger);
    color: var(--on-accent);
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.06);
  }
  .bubble.failed.animate-in {
    animation:
      bubble-in 220ms cubic-bezier(0.22, 1, 0.36, 1),
      failed-pulse 700ms ease-out 220ms 1;
  }
  @keyframes failed-pulse {
    0% {
      box-shadow:
        0 1px 2px rgba(0, 0, 0, 0.06),
        0 0 0 0 color-mix(in srgb, var(--danger) 50%, transparent);
    }
    100% {
      box-shadow:
        0 1px 2px rgba(0, 0, 0, 0.06),
        0 0 0 10px color-mix(in srgb, var(--danger) 0%, transparent);
    }
  }
  .bubble.queued {
    background: var(--bubble-sent);
    color: var(--on-accent);
    outline: 1.5px dashed var(--accent);
    outline-offset: -1.5px;
    animation: queued-breathe 2.6s ease-in-out infinite;
  }
  .bubble.queued.animate-in {
    animation:
      bubble-in 220ms cubic-bezier(0.22, 1, 0.36, 1),
      queued-breathe 2.6s ease-in-out 220ms infinite;
  }
  .bubble.queued.in-dht {
    background: var(--bubble-sent);
    outline-style: solid;
    animation: none;
  }
  @supports (background: color-mix(in srgb, red 50%, transparent)) {
    .bubble.queued {
      background: color-mix(in srgb, var(--bubble-sent) 70%, transparent);
      outline-color: color-mix(in srgb, var(--accent) 70%, transparent);
    }
    .bubble.queued.in-dht {
      background: color-mix(in srgb, var(--bubble-sent) 90%, transparent);
    }
  }
  .bubble.queued.in-dht.animate-in {
    animation: bubble-in 220ms cubic-bezier(0.22, 1, 0.36, 1);
  }
  @keyframes queued-breathe {
    0%,
    100% {
      opacity: 1;
    }
    50% {
      opacity: 0.78;
    }
  }
  .bubble.has-file {
    padding: 8px;
  }
  .bubble.media {
    padding: 0;
    gap: 0;
  }
  /* Clips the photo to the bubble's own corners, pinched ones included. */
  .bubble.media :global(.msg-content) {
    border-radius: inherit;
    overflow: hidden;
  }
  .bubble.media .offline-recv {
    margin: 4px 10px 0;
  }
  .bubble.media :global(.msg-meta.inline) {
    margin: 2px 10px 6px;
  }
  .msg-error {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    max-width: 100%;
    padding: 0 4px;
    font-size: 11px;
    line-height: 1.3;
    color: var(--danger);
  }
  .msg-error :global(svg) {
    flex-shrink: 0;
  }
  .msg-received-at {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 0 4px;
    font-size: 10.5px;
    line-height: 1;
    color: var(--text-muted);
    opacity: 0.75;
  }
  .reply-ref {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: var(--text-xs);
    padding: 6px 12px 14px;
    margin-bottom: -10px;
    background: var(--bg-hover);
    border-radius: var(--radius-lg);
    text-align: left;
    cursor: pointer;
    transition: background 140ms ease;
    max-width: min(70%, 420px);
    align-self: flex-start;
    color: var(--text-secondary);
    position: relative;
    z-index: 1;
  }
  .reply-ref.sent {
    align-self: flex-end;
  }
  @media (hover: hover) {
    .reply-ref:hover {
      background: color-mix(in srgb, var(--text-primary) 12%, transparent);
    }
  }
  .bubble.has-reply {
    position: relative;
    z-index: 2;
  }

  /* Received-offline marker: a received message that came in via the DHT
     store-and-forward channel while you were away, rather than live. Sits
     under the message body, muted so it never competes with the text. */
  .offline-recv {
    display: inline-flex;
    align-items: center;
    align-self: flex-start;
    gap: 4px;
    margin-top: 2px;
    font-size: 10.5px;
    line-height: 1.3;
    color: var(--text-muted);
    opacity: 0.9;
  }
  .offline-recv :global(svg) {
    flex-shrink: 0;
    opacity: 0.85;
  }
  .bubble-row {
    display: flex;
    align-items: center;
    gap: 12px;
    max-width: 100%;
  }
  .bubble-row.sent {
    flex-direction: row;
    justify-content: flex-end;
  }
  .bubble-anchor {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 3px;
    max-width: 100%;
    min-width: 0;
    position: relative;
  }
  .bubble-anchor.sent {
    align-self: flex-end;
    align-items: flex-end;
  }

  @media (max-width: 768px) {
    .bubble {
      font-size: var(--text-md);
    }
  }

  /* ── Flat layout ─────────────────────────────────────────────────────── */
  .msg-row[data-layout='flat'] {
    align-items: flex-start;
    border-radius: 0;
    padding: 0;
    background: transparent !important;
  }
  .msg-row[data-layout='flat'].sent {
    align-items: flex-start;
  }
  .msg-row[data-layout='flat'] .bubble-anchor {
    max-width: 100%;
    display: block;
    width: 100%;
    align-self: flex-start;
  }
  .msg-row[data-layout='flat'] .bubble,
  .msg-row[data-layout='flat'].received:not(.first) .bubble,
  .msg-row[data-layout='flat'].received:not(.last) .bubble,
  .msg-row[data-layout='flat'].sent:not(.first) .bubble,
  .msg-row[data-layout='flat'].sent:not(.last) .bubble {
    background: transparent;
    border-radius: 2px;
    box-shadow: none;
    animation: none;
    padding: 1px 0;
    max-width: 100%;
    width: 100%;
  }
  .msg-row[data-layout='flat'] .bubble.sent {
    background: transparent;
    color: var(--text-primary);
  }
  .msg-row[data-layout='flat'] .bubble.failed {
    background: transparent;
    color: var(--danger);
    animation: none;
  }
  .msg-row[data-layout='flat'] .bubble.queued {
    background: transparent;
    color: var(--text-muted);
    outline: none;
    animation: none;
  }
  .msg-row[data-layout='flat'] .bubble.sending {
    opacity: 0.6;
  }
  .msg-row[data-layout='flat'] .bubble.sending::after {
    display: none;
  }
  .msg-row[data-layout='flat'] .reply-ref,
  .msg-row[data-layout='flat'] .reply-ref.sent {
    align-self: flex-start;
    border-radius: var(--radius-sm);
  }
</style>
