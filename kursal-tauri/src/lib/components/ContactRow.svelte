<script lang="ts">
  import { Pin, PinOff, BellOff, MoreHorizontal, Check, Mail, Archive } from '@lucide/svelte';
  import { contactsState } from '#lib/state/contacts.svelte.js';
  import { messagesState } from '#lib/state/messages.svelte.js';
  import { pinnedConvosState } from '#lib/state/pinnedConvos.svelte.js';
  import { viewport } from '#lib/state/viewport.svelte.js';
  import { swipe, longPress } from '#lib/utils/gestures.js';
  import { toggleRead, togglePinned, toggleArchived } from '#lib/utils/contactActions.js';
  import { DUR, project } from '#lib/utils/motion.js';
  import { isImeKey } from '#lib/utils/ime.js';
  import * as haptics from '#lib/utils/haptics.js';
  import { typingState } from '#lib/state/typing.svelte.js';
  import { draftsState } from '#lib/state/drafts.svelte.js';
  import { formatTimeShort } from '#lib/utils/dateFormat.svelte.js';
  import Avatar from '#lib/components/Avatar.svelte';
  import StatusDot from '#lib/components/StatusDot.svelte';
  import Badge from '#lib/components/Badge.svelte';
  import { t } from '#lib/i18n/index.js';
  import type { ContactResponse } from '#lib/types.js';

  let {
    contact,
    index,
    active,
    statusLabel,
    lastMessageTs,
    renaming,
    renameValue = $bindable(''),
    onOpen,
    onOpenMenu,
    onCommitRename,
    onCancelRename,
  }: {
    contact: ContactResponse;
    index: number;
    active: boolean;
    statusLabel: string;
    lastMessageTs: number;
    renaming: boolean;
    renameValue?: string;
    onOpen: () => void;
    onOpenMenu: (x: number, y: number, flipY?: number) => void;
    onCommitRename: () => void;
    onCancelRename: () => void;
  } = $props();

  const unread = $derived(messagesState.unreadFor(contact.userId));
  const unreadCapped = $derived(messagesState.unreadCappedFor(contact.userId));
  const status = $derived(contactsState.connectionStatus[contact.userId]);
  const pinned = $derived(pinnedConvosState.has(contact.userId));

  function focusOnMount(node: HTMLInputElement) {
    node.focus();
    node.select();
  }

  const HOVER_INTENT_MS = 120;
  let hoverTimer: ReturnType<typeof setTimeout> | undefined;

  function warm() {
    messagesState.prefetch(contact.userId);
  }

  function onPointerEnter(e: PointerEvent) {
    if (e.pointerType === 'mouse') hoverTimer = setTimeout(warm, HOVER_INTENT_MS);
  }

  function onPointerLeave() {
    clearTimeout(hoverTimer);
  }

  $effect(() => onPointerLeave);

  const ACT_AT = 72;
  const ARCHIVE_AT = 0.55;
  const READ_MAX = 110;

  let rowWidth = $state(0);
  let swipeDx = $state(0);
  let following = $state(false);

  type Stage = 'read' | 'pin' | 'archive' | null;

  function stageFor(dx: number): Stage {
    if (dx >= ACT_AT) return 'read';
    if (dx <= -rowWidth * ARCHIVE_AT) return 'archive';
    if (dx <= -ACT_AT) return 'pin';
    return null;
  }

  const stage = $derived(stageFor(swipeDx));

  function resist(dx: number): number {
    if (dx < 0) return Math.max(dx, -rowWidth);
    if (dx <= READ_MAX) return dx;
    return READ_MAX + (dx - READ_MAX) / 4;
  }

  function onSwipeMove({ dx }: { dx: number }) {
    following = true;
    const next = resist(dx);
    if (stageFor(next) !== stageFor(swipeDx)) void haptics.select();
    swipeDx = next;
  }

  function onSwipeEnd({ dx, vx }: { dx: number; vx: number }) {
    following = false;
    const flung = resist(dx + project(vx) * 0.15);
    const done = stageFor(Math.abs(flung) > Math.abs(swipeDx) ? flung : swipeDx);
    if (done === 'archive') {
      swipeDx = -rowWidth;
      setTimeout(() => {
        toggleArchived(contact.userId);
        swipeDx = 0;
      }, DUR.base);
      return;
    }
    swipeDx = 0;
    if (done === 'read') toggleRead(contact.userId);
    if (done === 'pin') togglePinned(contact.userId);
  }
</script>

<div
  class={['contact-row-wrap', { swipeable: viewport.touch }]}
  bind:clientWidth={rowWidth}
  {@attach swipe(() => ({
    enabled: viewport.touch && !renaming,
    onMove: onSwipeMove,
    onEnd: onSwipeEnd,
  }))}
>
  {#if swipeDx !== 0}
    <div
      class={['swipe-act', { end: swipeDx < 0, armed: stage !== null }]}
      data-stage={stage ?? (swipeDx > 0 ? 'read' : 'pin')}
      style:width="{Math.abs(swipeDx)}px"
      aria-hidden="true"
    >
      {#if swipeDx > 0}
        {#if unread > 0}<Check size={18} />{:else}<Mail size={18} />{/if}
      {:else if stage === 'archive'}
        <Archive size={18} />
      {:else if pinned}
        <PinOff size={18} />
      {:else}
        <Pin size={18} />
      {/if}
    </div>
  {/if}
  <button
    class={['contact-row', { active, following, 'pinned-convo': pinned, unread: unread > 0 }]}
    style="animation-delay: {Math.min(index * 30, 180)}ms"
    style:translate={swipeDx ? `${swipeDx}px 0` : undefined}
    oncontextmenu={(e) => {
      e.preventDefault();
      onOpenMenu(e.clientX, e.clientY);
    }}
    {@attach longPress(() => ({
      enabled: viewport.touch && !renaming,
      onPress: ({ x, y }) => onOpenMenu(x, y),
    }))}
    onpointerenter={onPointerEnter}
    onpointerleave={onPointerLeave}
    onpointerdown={warm}
    onclick={onOpen}
  >
    <div class="contact-avatar">
      <Avatar name={contact.displayName} src={contact.avatarPath} size={42} />
      <StatusDot status={status ?? 'disconnected'} label={statusLabel} />
    </div>
    <div class="contact-meta">
      <div class="contact-top">
        {#if pinned}
          <span class="convo-pin"><Pin size={11} /></span>
        {/if}
        {#if renaming}
          <input
            class="rename-input"
            bind:value={renameValue}
            maxlength="32"
            placeholder={contact.profileName ?? contact.displayName}
            {@attach focusOnMount}
            onclick={(e) => e.stopPropagation()}
            onblur={onCancelRename}
            onkeydown={(e) => {
              e.stopPropagation();
              if (isImeKey(e)) return;
              if (e.key === 'Escape') onCancelRename();
              // The row is a button, and Enter or Space typed here would press it.
              if (e.key !== 'Enter') return;
              e.preventDefault();
              onCommitRename();
            }}
            onkeyup={(e) => e.key === ' ' && e.preventDefault()}
          />
        {:else}
          <span class="contact-name">{contact.displayName}</span>
        {/if}
        {#if contactsState.isMuted(contact.userId)}
          <span class="convo-muted" title={t('layout.contactMenu.mutedIndicator')}>
            <BellOff size={11} />
          </span>
        {/if}
        {#if lastMessageTs}
          <span class="contact-time">{formatTimeShort(lastMessageTs)}</span>
        {/if}
      </div>
      <div class="contact-bottom">
        {#if typingState.isTyping(contact.userId)}
          <span class="contact-preview typing">{t('layout.typing')}</span>
        {:else if draftsState.get(contact.userId)}
          <span class="contact-preview draft">{t('layout.draftIndicator')}</span>
        {:else}
          <span class="contact-status-text">{statusLabel}</span>
        {/if}
        {#if unread > 0}
          <Badge count={unread} capped={unreadCapped} />
        {/if}
      </div>
    </div>
  </button>
  <button
    class="row-menu-btn"
    aria-label={t('layout.contactMenu.more')}
    aria-haspopup="menu"
    onclick={(e) => {
      e.stopPropagation();
      // detail 0 is a key press, which has no pointer position.
      if (e.detail === 0) {
        const r = e.currentTarget.getBoundingClientRect();
        onOpenMenu(r.left, r.bottom, r.top);
        return;
      }
      onOpenMenu(e.clientX, e.clientY);
    }}
  >
    <MoreHorizontal size={16} />
  </button>
</div>

<style>
  .contact-row-wrap {
    position: relative;
    content-visibility: auto;
    contain-intrinsic-block-size: auto 61px;
  }
  .contact-row-wrap.swipeable {
    touch-action: pan-y;
  }
  .swipe-act {
    position: absolute;
    top: 0;
    bottom: 1px;
    left: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    overflow: hidden;
    border-radius: var(--radius-md);
    background: var(--accent-dim);
    color: var(--accent);
    transition:
      background var(--dur-fast) ease,
      color var(--dur-fast) ease;
  }
  .swipe-act.end {
    left: auto;
    right: 0;
  }
  .swipe-act.armed {
    background: var(--accent-solid);
    color: var(--on-accent);
  }
  .swipe-act.armed[data-stage='archive'] {
    background: var(--warning);
    color: var(--on-warning);
  }
  .swipe-act :global(svg) {
    flex-shrink: 0;
    transition: scale var(--dur-base) var(--ease-spring);
  }
  .swipe-act.armed :global(svg) {
    scale: 1.15;
  }
  .contact-row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 9px 10px;
    border-radius: var(--radius-md);
    text-align: left;
    transition:
      background var(--transition),
      transform var(--transition),
      box-shadow var(--transition),
      translate var(--dur-base) var(--ease-spring),
      scale 380ms var(--ease-out);
    margin-bottom: 1px;
    animation: row-slide-in 0.22s cubic-bezier(0.22, 1, 0.36, 1) both;
  }
  @keyframes row-slide-in {
    from {
      opacity: 0;
      transform: translateX(-8px);
    }
    to {
      opacity: 1;
      transform: translateX(0);
    }
  }
  @media (hover: hover) {
    .contact-row:hover {
      background: var(--bg-hover);
    }
  }
  .contact-row:active {
    background: color-mix(in srgb, var(--accent-solid) 20%, transparent);
  }
  .contact-row.following {
    transition: none;
  }
  .contact-row:global([data-pressing]) {
    scale: 0.97;
  }
  .contact-row:focus-visible {
    outline-offset: -2px;
    border-radius: var(--radius-md);
  }
  .contact-row.active {
    background: var(--accent-dim);
    box-shadow: inset 2px 0 0 var(--accent);
  }
  .contact-row.active .contact-name {
    color: var(--accent-hover);
  }
  .contact-row.pinned-convo {
    background: color-mix(in srgb, var(--accent) 5%, transparent);
  }
  .contact-avatar {
    position: relative;
    flex-shrink: 0;
  }
  .contact-avatar :global(.status-dot) {
    position: absolute;
    bottom: -1px;
    right: -1px;
    border: 2px solid var(--bg-secondary);
  }
  .contact-meta {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .contact-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .contact-name {
    font-size: 14px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--text-primary);
    flex: 1;
    min-width: 0;
  }
  .contact-row.unread .contact-name {
    font-weight: 700;
  }
  .rename-input {
    flex: 1;
    min-width: 0;
    background: var(--bg-input);
    border: 1px solid var(--accent-selected);
    border-radius: var(--radius-sm);
    padding: 2px 6px;
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
  }
  .contact-time {
    font-size: var(--text-2xs);
    color: var(--text-muted);
    flex-shrink: 0;
  }
  .contact-row.unread .contact-time {
    color: var(--accent);
    font-weight: 600;
  }
  .contact-bottom {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .contact-preview,
  .contact-status-text {
    font-size: 12.5px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    flex: 1;
    min-width: 0;
  }
  .contact-row.unread .contact-preview {
    color: var(--text-secondary);
  }
  .contact-preview.draft {
    color: var(--accent);
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .contact-preview.typing {
    color: var(--accent);
    font-style: italic;
    animation: typing-pulse 1.4s ease-in-out infinite;
  }
  @keyframes typing-pulse {
    0%,
    100% {
      opacity: 1;
    }
    50% {
      opacity: 0.55;
    }
  }
  .convo-pin,
  .convo-muted {
    display: inline-flex;
    align-items: center;
    color: var(--text-muted);
    flex-shrink: 0;
  }
  .row-menu-btn {
    position: absolute;
    top: 50%;
    right: 10px;
    transform: translateY(-50%);
    width: 26px;
    height: 26px;
    border-radius: var(--radius-sm);
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    background: var(--bg-tertiary);
    box-shadow: var(--shadow-1);
    opacity: 0;
    pointer-events: none;
    transition:
      opacity var(--transition),
      background var(--transition);
  }
  .row-menu-btn:focus-visible {
    opacity: 1;
    pointer-events: auto;
  }
  @media (hover: hover) {
    .row-menu-btn:hover {
      background: var(--bg-hover);
      color: var(--text-primary);
    }
    .contact-row-wrap:hover .row-menu-btn {
      opacity: 1;
      pointer-events: auto;
    }
    .contact-row-wrap:hover .contact-top,
    .contact-row-wrap:hover .contact-bottom {
      padding-right: 28px;
    }
  }
  @media (max-width: 768px) {
    .contact-row {
      padding: 11px 10px;
    }
    /* Row actions are hover-only; on touch use long-press / contextmenu. */
    .row-menu-btn {
      display: none;
    }
  }
</style>
