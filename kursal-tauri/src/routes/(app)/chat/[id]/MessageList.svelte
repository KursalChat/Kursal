<script lang="ts">
  import type { Snippet } from 'svelte';
  import { t } from '#lib/i18n/index.js';
  import { CloudUpload, CircleAlert, Check, CheckCheck } from '@lucide/svelte';
  import Avatar from '#lib/components/Avatar.svelte';
  import Spinner from '#lib/components/Spinner.svelte';
  import { appearanceState } from '#lib/state/appearance.svelte.js';
  import { profileState } from '#lib/state/profile.svelte.js';
  import { typingState } from '#lib/state/typing.svelte.js';
  import type { ContactResponse, MessageResponse } from '#lib/types.js';
  import type { MessageGroup, ImageRun } from './chat-grouping';
  import { formatTime, isSameDay } from '#lib/utils/dateFormat.svelte.js';
  import { formatDaySeparator, flatStatusLabel } from './chat-utils';
  import EmptyChat from './EmptyChat.svelte';
  import ChatSkeleton from './ChatSkeleton.svelte';
  import ChatSeparator from './ChatSeparator.svelte';
  import CallLine from './CallLine.svelte';
  import PinLine from './PinLine.svelte';
  import TypingIndicator from './TypingIndicator.svelte';
  import ImageStackBubble from './ImageStackBubble.svelte';
  import { idleStuck } from '#lib/utils/idleStuck.js';

  interface Props {
    /** The scroll container. Bound so the parent keeps owning scroll behaviour. */
    listEl: HTMLElement | null;
    hoveredMessageId: string | null;
    contact: ContactResponse;
    messageGroups: MessageGroup[];
    isEmpty: boolean;
    loading: boolean;
    gapNotices: { counter: number }[];
    firstUnreadId: string | null;
    loadingOlder: boolean;
    loadingNewer: boolean;
    terminated: boolean;
    onScroll: () => void;
    imageRuns: (msgs: MessageResponse[]) => ImageRun[];
    onOpenStackImage: (m: MessageResponse, msgs: MessageResponse[]) => void;
    onDownloadStack: (msgs: MessageResponse[]) => void;
    onStackContextMenu: (e: MouseEvent, m: MessageResponse) => void;
    onSayHi: () => void;
    onVerify: () => void;
    onViewPinned: (messageId: string) => void;
    keepMountedIds: string[];
    revealId: string | null;
    msgBubble: Snippet<[MessageResponse, number, number, boolean]>;
  }

  let {
    listEl = $bindable(),
    hoveredMessageId = $bindable(),
    contact,
    messageGroups,
    isEmpty,
    loading,
    gapNotices,
    firstUnreadId,
    loadingOlder,
    loadingNewer,
    terminated,
    onScroll,
    imageRuns,
    onOpenStackImage,
    onDownloadStack,
    onStackContextMenu,
    onSayHi,
    onVerify,
    onViewPinned,
    keepMountedIds,
    revealId,
    msgBubble,
  }: Props = $props();

  const groupFirstId = (g: MessageGroup): string | undefined => g.messages[0]?.id;

  interface Section {
    key: string;
    tier: number;
    day: number | null;
    items: { group: MessageGroup; gi: number; runs: ImageRun[] }[];
  }

  // A sticky pill is only pushed out by the box it lives in, so each day (and
  // each offline tier) gets its own section instead of one flat sibling list.
  const sections = $derived.by(() => {
    const out: Section[] = [];
    messageGroups.forEach((group, gi) => {
      const last = out[out.length - 1];
      const continues =
        last &&
        last.tier === group.tier &&
        (group.tier > 0 || isSameDay(group.timestamp, last.items[0].group.timestamp));
      const item = { group, gi, runs: imageRuns(group.messages) };
      if (continues) last.items.push(item);
      else
        out.push({
          key: `${group.tier}:${gi}`,
          tier: group.tier,
          day: group.tier === 0 ? group.timestamp : null,
          items: [item],
        });
    });
    return out;
  });

  // Only groups near the viewport keep their bubbles mounted
  const OVERSCAN_MIN = 800;
  const heights = new Map<string, number>();
  let bandFrom = 0;
  let bandTo = Number.MAX_SAFE_INTEGER;
  let mountVersion = $state(0);
  let refreshFrame = 0;

  const stickyIds = $derived(
    new Set(revealId === null ? keepMountedIds : [...keepMountedIds, revealId])
  );

  const groupKey = (g: MessageGroup): string => g.messages[0]?.id ?? '';

  const mountState = $derived.by(() => {
    void mountVersion;
    const mounted: boolean[] = new Array(messageGroups.length);
    const placeholder: (number | undefined)[] = new Array(messageGroups.length);
    for (let gi = 0; gi < messageGroups.length; gi++) {
      const group = messageGroups[gi];
      const height = heights.get(groupKey(group));
      placeholder[gi] = height;
      mounted[gi] =
        height === undefined ||
        (gi >= bandFrom && gi <= bandTo) ||
        (stickyIds.size > 0 && group.messages.some((m) => stickyIds.has(m.id)));
    }
    return { mounted, placeholder };
  });

  function refresh() {
    const el = listEl;
    if (!el) return;
    const nodes = el.querySelectorAll<HTMLElement>('.msg-group');
    if (nodes.length === 0) return;

    const scrollTop = el.scrollTop;
    const origin = el.getBoundingClientRect().top - scrollTop;
    const overscan = Math.max(OVERSCAN_MIN, el.clientHeight * 1.5);
    const bandTopPx = scrollTop - overscan;
    const bandBottomPx = scrollTop + el.clientHeight + overscan;

    let first = -1;
    let last = -1;
    let changed = false;
    for (const node of nodes) {
      const rect = node.getBoundingClientRect();
      const top = rect.top - origin;
      if (top + rect.height >= bandTopPx && top <= bandBottomPx) {
        const gi = Number(node.dataset.gi);
        if (first === -1) first = gi;
        last = gi;
      }
      const key = node.dataset.gk;
      if (key && node.dataset.ph !== '1' && heights.get(key) !== rect.height) {
        heights.set(key, rect.height);
        changed = true;
      }
    }
    if (first !== -1 && (first !== bandFrom || last !== bandTo)) {
      bandFrom = first;
      bandTo = last;
      changed = true;
    }
    if (changed) mountVersion += 1;
  }

  function scheduleRefresh() {
    if (refreshFrame) return;
    refreshFrame = requestAnimationFrame(() => {
      refreshFrame = 0;
      refresh();
    });
  }

  function handleScroll() {
    onScroll();
    scheduleRefresh();
  }

  let measuredFor = '';

  $effect(() => {
    const stamp = `${contact.userId}:${appearanceState.layout}`;
    if (stamp === measuredFor) return;
    measuredFor = stamp;
    heights.clear();
    bandFrom = 0;
    bandTo = Number.MAX_SAFE_INTEGER;
    mountVersion += 1;
  });

  $effect(() => {
    void messageGroups;
    scheduleRefresh();
  });

  $effect(() => {
    if (!listEl) return;
    const ro = new ResizeObserver(scheduleRefresh);
    ro.observe(listEl);
    return () => {
      ro.disconnect();
      cancelAnimationFrame(refreshFrame);
      refreshFrame = 0;
    };
  });
</script>

<div
  class="messages"
  bind:this={listEl}
  aria-busy={loading}
  onscroll={handleScroll}
  {@attach idleStuck('.day-separator')}
>
  {#snippet flatStatus(status: string)}
    {#if status === 'sending'}
      <Spinner size={11} color="currentColor" />
    {:else if status === 'queued' || status === 'queued_in_dht'}
      <CloudUpload size={12} />
    {:else if status === 'delivered'}
      <Check size={12} />
    {:else if status === 'offline_delivered' || status === 'read'}
      <CheckCheck size={12} />
    {:else if status === 'failed'}
      <CircleAlert size={12} />
    {/if}
  {/snippet}

  {#if loadingOlder}
    <div class="loading-older"><Spinner size={16} /></div>
  {/if}
  {#if loading}
    <ChatSkeleton />
  {:else if isEmpty}
    <div class="empty-host">
      <EmptyChat
        name={contact.displayName}
        avatar={contact.avatarPath}
        verified={contact.verified}
        canMessage={!contact.blocked && !terminated}
        {onSayHi}
        {onVerify}
      />
    </div>
  {:else}
    <div class="msg-spacer"></div>

    {#each sections as section (section.key)}
      <div class="day-section">
        {#if section.tier > 0}
          <ChatSeparator
            variant={section.tier === 1 ? 'offline-stored' : 'offline-waiting'}
            label={
              section.tier === 1
                ? t('chat.offline.sectionStored')
                : t('chat.offline.sectionWaiting')
            }
          />
        {/if}
        {#if section.day !== null}
          <ChatSeparator variant="day" label={formatDaySeparator(section.day)} />
        {/if}
        {#each section.items as { group, gi, runs } (gi)}
          {#if firstUnreadId && groupFirstId(group) === firstUnreadId}
            <ChatSeparator
              variant="unread"
              label={t('chat.conversation.newMessages')}
              ariaLabel={t('chat.conversation.newMessages')}
            />
          {/if}
          {#if group.kind === 'call'}
            {const rec = $derived(group.messages[0]?.callDetails)}
            {#if rec}
              <CallLine {rec} direction={group.direction} timestamp={group.timestamp} />
            {/if}
          {:else if group.kind === 'pin'}
            {const rec = $derived(group.messages[0]?.pinDetails)}
            {#if rec}
              <PinLine
                pinned={rec.pinned}
                direction={group.direction}
                peerName={contact.displayName}
                timestamp={group.timestamp}
                onView={() => onViewPinned(rec.targetId)}
              />
            {/if}
          {:else}
            {const live = $derived(mountState.mounted[gi])}
            <div
              class={[
                'msg-group',
                {
                  sent: group.direction === 'sent' && appearanceState.layout === 'bubble',
                  idle: !live,
                },
              ]}
              style:height={live ? null : `${mountState.placeholder[gi]}px`}
              data-gi={gi}
              data-gk={group.messages[0]?.id}
              data-ph={live ? null : '1'}
            >
              {#if live}
                {#if
                  group.tier === 0 &&
                  gi > 0 &&
                  isSameDay(group.timestamp, messageGroups[gi - 1].timestamp) &&
                  group.timestamp - messageGroups[gi - 1].timestamp > 3600000
                }
                  <ChatSeparator variant="time" label={formatTime(group.timestamp)} />
                {/if}

                {#if appearanceState.layout === 'flat'}
                  {#each runs as run (run.msgs[0].id)}
                    {const msg = $derived(run.msgs[0])}
                    {const mi = $derived(run.startIdx)}
                    <div
                      class={[
                        'flat-row',
                        { 'group-start': mi === 0, hovered: hoveredMessageId === msg.id },
                      ]}
                      data-dir={group.direction}
                      role="presentation"
                      onmouseenter={() => (hoveredMessageId = msg.id)}
                      onmouseleave={() => (hoveredMessageId = null)}
                    >
                      <div class="flat-aside">
                        {#if mi === 0}
                          <Avatar
                            name={
                              group.direction === 'received'
                                ? contact.displayName
                                : profileState.displayName
                            }
                            src={
                              group.direction === 'received'
                                ? contact.avatarPath
                                : profileState.avatarPath
                            }
                            size={32}
                          />
                        {:else}
                          <span class="flat-thread" aria-hidden="true"></span>
                          <time class="flat-gutter-time">{formatTime(msg.timestamp)}</time>
                        {/if}
                      </div>
                      <div class="flat-body">
                        {#if mi === 0}
                          <div class="flat-header-line">
                            <span
                              class={['flat-sender-name', { sent: group.direction === 'sent' }]}
                            >
                              {group.direction === 'received'
                                ? contact.displayName
                                : t('chat.conversation.you')}
                            </span>
                            <span class="flat-prompt" aria-hidden="true">~</span>
                            <time class="flat-time">{formatTime(msg.timestamp)}</time>
                          </div>
                        {/if}
                        {#if run.msgs.length > 1}
                          <ImageStackBubble
                            msgs={run.msgs}
                            direction={group.direction}
                            onOpen={onOpenStackImage}
                            onDownloadAll={onDownloadStack}
                            onContextMenu={onStackContextMenu}
                          />
                        {:else}
                          {@render msgBubble(msg, mi, group.messages.length, true)}
                        {/if}
                      </div>
                    </div>
                  {/each}
                  {#if group.direction === 'sent' && gi === messageGroups.length - 1}
                    {const lastStatus = $derived(
                      group.messages[group.messages.length - 1]?.status ?? 'delivered'
                    )}
                    <div class="flat-group-status" data-status={lastStatus}>
                      {@render flatStatus(lastStatus)}
                      <span>{flatStatusLabel(lastStatus)}</span>
                    </div>
                  {/if}
                {:else}
                  <div class={['group-body', { sent: group.direction === 'sent' }]}>
                    <div class={['group-messages', { sent: group.direction === 'sent' }]}>
                      {#each runs as run (run.msgs[0].id)}
                        {#if run.msgs.length > 1}
                          <ImageStackBubble
                            msgs={run.msgs}
                            direction={group.direction}
                            onOpen={onOpenStackImage}
                            onDownloadAll={onDownloadStack}
                            onContextMenu={onStackContextMenu}
                          />
                        {:else}
                          {@render msgBubble(
                            run.msgs[0],
                            run.startIdx,
                            group.messages.length,
                            false
                          )}
                        {/if}
                      {/each}
                    </div>
                  </div>
                {/if}
              {/if}
            </div>
          {/if}
        {/each}
      </div>
    {/each}
  {/if}

  {#each gapNotices as gap (gap.counter)}
    <div class="gap-notice" role="note">
      <span>{t('chat.conversation.offlineGapSkipped')}</span>
    </div>
  {/each}

  {#if loadingNewer}
    <div class="loading-older"><Spinner size={16} /></div>
  {/if}

  {#if typingState.isTyping(contact.userId)}
    <TypingIndicator
      name={contact.displayName}
      avatar={contact.avatarPath}
      flat={appearanceState.layout === 'flat'}
    />
  {/if}

  <div class="composer-clearance" aria-hidden="true"></div>
</div>

<style>
  .messages {
    flex: 1;
    min-height: 0;
    width: 100%;
    max-width: var(--chat-max);
    margin-inline: auto;
    overflow-y: auto;
    overflow-x: hidden;
    --msg-pad-x: 16px;
    padding: 16px calc(var(--msg-pad-x) + var(--safe-right)) 0
      calc(var(--msg-pad-x) + var(--safe-left));
    display: flex;
    flex-direction: column;
    gap: 2px;
    overscroll-behavior: contain;
    -webkit-mask-image: linear-gradient(to bottom, transparent 0, black 14px);
    mask-image: linear-gradient(to bottom, transparent 0, black 14px);
    scrollbar-width: thin;
  }

  .day-section {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .msg-group {
    margin-top: 6px;
  }
  .msg-group + .msg-group {
    margin-top: 10px;
  }
  .msg-group.idle {
    flex: 0 0 auto;
  }

  .loading-older {
    display: flex;
    justify-content: center;
    padding: 10px 0 6px;
  }

  .msg-spacer {
    margin-top: auto;
  }

  .empty-host {
    flex: 1 0 auto;
    display: flex;
  }
  /* Real element (not padding) reserving room under the last message for the
     floating composer + queue bar. WebKit drops bottom padding from a scroll
     container's scrollable range, which would hide the last messages behind
     the composer; a flex child is always scrollable-to. */
  .composer-clearance {
    flex: 0 0 auto;
    height: calc(var(--composer-h, 76px) + 24px);
  }

  .gap-notice {
    display: flex;
    justify-content: center;
    align-self: center;
    margin: 8px auto;
    padding: 4px 12px;
    font-size: 11.5px;
    font-style: italic;
    color: var(--text-muted);
  }

  .group-body {
    display: flex;
    gap: 8px;
    max-width: 100%;
    align-items: flex-end;
  }
  .group-body.sent {
    justify-content: flex-end;
  }

  .group-messages {
    display: flex;
    flex-direction: column;
    gap: 2px;
    max-width: min(72%, 620px);
    min-width: 0;
  }
  .group-messages.sent {
    align-items: flex-end;
  }

  /* ── Flat layout (terminal-hybrid) ──────────────────────────────
     Avatar leads each sender group; follow-up lines are stitched by an
     accent "thread" rule down the gutter, colored by who is speaking.
     Name + time render as a mono prompt so the log reads like a terminal
     while the message body stays in the friendly body face. */
  .flat-row {
    position: relative;
    display: flex;
    align-items: flex-start;
    gap: 10px;
    /* bleed into .messages padding so hover bg spans full width and adjacent
       rows highlight as one continuous block */
    margin: 0 calc(-1 * var(--msg-pad-x, 16px));
    padding: 1px 16px;
    border-radius: 0;
  }
  .flat-row.group-start {
    margin-top: 12px;
  }
  .flat-row.hovered {
    background: var(--bg-hover);
  }
  @media (hover: hover) {
    .flat-row:hover {
      background: var(--bg-hover);
    }
  }
  .flat-aside {
    position: relative;
    width: 34px;
    flex-shrink: 0;
    align-self: stretch;
    display: flex;
    align-items: flex-start;
    justify-content: center;
    padding-top: 1px;
  }
  /* thread rule: a continuous vertical line descending from the avatar,
     tinting the whole group by direction (accent = you, hairline = them) */
  .flat-thread {
    position: absolute;
    top: 0;
    bottom: 0;
    left: 50%;
    width: 2px;
    transform: translateX(-50%);
    border-radius: 2px;
    background: var(--border);
    transition: opacity 0.14s ease;
  }
  .flat-row[data-dir='sent'] .flat-thread {
    background: color-mix(in srgb, var(--accent) 60%, transparent);
  }
  /* follow-up rows swap their thread segment for a mono timestamp on hover */
  .flat-gutter-time {
    position: absolute;
    top: 0;
    right: 2px;
    height: 20px;
    display: flex;
    align-items: center;
    font-family: var(--font-mono);
    font-size: 10px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
    line-height: 1;
    opacity: 0;
    transition: opacity 0.14s ease;
    white-space: nowrap;
    pointer-events: none;
  }
  .flat-row.hovered .flat-thread {
    opacity: 0;
  }
  @media (hover: hover) {
    .flat-row:hover .flat-thread {
      opacity: 0;
    }
  }
  .flat-row.hovered .flat-gutter-time {
    opacity: 1;
  }
  @media (hover: hover) {
    .flat-row:hover .flat-gutter-time {
      opacity: 1;
    }
  }
  .flat-body {
    flex: 1;
    min-width: 0;
    padding-right: 8px;
  }
  .flat-header-line {
    display: flex;
    align-items: baseline;
    gap: 6px;
    margin-bottom: 2px;
  }
  .flat-sender-name {
    font-family: var(--font-mono);
    font-size: 12.5px;
    font-weight: 600;
    letter-spacing: -0.01em;
    color: var(--text-primary);
    line-height: 1.2;
  }
  .flat-sender-name.sent {
    color: var(--accent);
  }
  .flat-prompt {
    font-family: var(--font-mono);
    font-size: var(--text-xs);
    color: var(--text-muted);
    line-height: 1.2;
  }
  .flat-time {
    font-family: var(--font-mono);
    font-size: 10.5px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
    line-height: 1;
  }
  /* one status line per group, sitting just below the group's last message and
     aligned under the message text (Slack/iMessage-style) */
  .flat-group-status {
    display: flex;
    align-items: center;
    gap: 5px;
    padding-left: 44px;
    margin-top: 3px;
    font-family: var(--font-mono);
    font-size: 10.5px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }
  .flat-group-status :global(svg) {
    flex-shrink: 0;
  }
  .flat-group-status[data-status='offline_delivered'] {
    color: var(--text-secondary);
  }
  .flat-group-status[data-status='read'] {
    color: var(--success);
  }
  .flat-group-status[data-status='failed'] {
    color: var(--danger);
  }

  @media (max-width: 768px) {
    .messages {
      padding: 12px 10px 48px;
    }
    .group-messages {
      max-width: 82%;
    }
  }

  @media (max-width: 480px) {
    .group-messages {
      max-width: 86%;
    }
  }
</style>
