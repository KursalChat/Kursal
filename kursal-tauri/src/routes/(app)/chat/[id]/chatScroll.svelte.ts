import { flushSync, tick, untrack } from 'svelte';
import { t } from '#lib/i18n/index.js';
import { messagesState } from '#lib/state/messages.svelte.js';
import { notifications } from '#lib/state/notifications.svelte.js';
import { uiState } from '#lib/state/ui.svelte.js';
import { appFocusState } from '#lib/state/appFocus.svelte.js';
import * as haptics from '#lib/utils/haptics.js';
import type { MessageResponse } from '#lib/types.js';
import { handleMarkdownAuxClick, handleMarkdownClick, handleMarkdownKeydown } from './chat-utils';
import type { ChatData } from './chatData.svelte';

interface Place {
  id: string;
  offset: number;
}

// The top visible message of each chat, which outlives its loaded window. No entry
// means the chat was never opened or was left at the bottom, so it starts there.
const scrollMemory = new Map<string, Place>();

const UNREAD_TAIL_LIMIT = 5;
const READ_DWELL_MS = 2500;
const PIN_ANCHOR = 56;

// Owns the message list viewport: where it sits, what loads as it moves, and
// when sitting at the bottom counts as reading.
export class ChatScroll {
  listEl = $state<HTMLElement | null>(null);
  isScrolledToBottom = $state(true);
  isAtMaxBottom = $state(true);
  farFromBottom = $state(false);
  unreadCount = $state(0);
  unreadBarShown = $state(false);
  loadingOlder = $state(false);
  loadingNewer = $state(false);
  jumping = $state(false);
  activePinId = $state<string | null>(null);
  revealId = $state<string | null>(null);
  #hasFocus = $state(true);
  windowFocused = $derived(this.#hasFocus && !appFocusState.locked);

  // Where the view sat when the user marked the chat unread, so the mark can be
  // released the first time they move off (or onto) the bottom themselves.
  #bottomAtMark = $state<boolean | null>(null);
  #needInitialScroll = $state(false);
  // Set once the chat's load ended, even in failure, so the first scroll can't wait forever.
  #settledId = $state<string | null>(null);
  #place: Place | null = null;
  #seekingPlace = $state(false);
  #prevLength = 0;
  #prevLastId: string | null = null;
  #prevFirstId: string | null = null;
  #scrollFrame = 0;
  #programmaticUntil = 0;
  #readTimer: ReturnType<typeof setTimeout> | null = null;

  #data: ChatData;
  #onUserScroll: () => void;

  constructor(data: ChatData, onUserScroll: () => void) {
    this.#data = data;
    this.#onUserScroll = onUserScroll;

    $effect(() => this.#trackWindowFocus());
    $effect(() => this.#enterChat());
    $effect(() => this.#followPendingJump());
    $effect(() => this.#observeDelayed());
    $effect(() => this.#wireMarkdownLinks());
    $effect(() => this.#repinOnResize());
    $effect(() => this.#followNewMessages());

    $effect(() => {
      void messagesState.pinnedFor(data.contactId);
      void messagesState.forContact(data.contactId);
      if (!this.listEl) return;
      const raf = requestAnimationFrame(() => this.updateActivePin());
      return () => cancelAnimationFrame(raf);
    });

    $effect(() => {
      void data.firstUnreadId;
      void data.unreadRunCount;
      void data.messages.length;
      if (!this.listEl) return;
      const raf = requestAnimationFrame(() => this.updateUnreadBar());
      return () => cancelAnimationFrame(raf);
    });

    // Suppression exists so the auto-read can't undo the click on the spot. Once
    // the user scrolls off the bottom, or reaches it from elsewhere, that is a
    // deliberate move and reading takes over again.
    $effect(() => {
      const mark = this.#bottomAtMark;
      if (mark === null || !data.contactId || this.isAtMaxBottom === mark) return;
      this.#bottomAtMark = null;
      messagesState.clearMarkedUnread(data.contactId);
    });

    $effect(() => {
      void data.contactId;
      void this.isAtMaxBottom;
      void this.windowFocused;
      // A message arriving while you sit at the bottom has to start its own dwell.
      void data.pendingUnread;
      this.scheduleRead();
      return () => this.cancelScheduledRead();
    });

    $effect(() => {
      const id = data.contactId;
      const unreadId = data.firstUnreadId;
      void data.messages.length;
      if (!id || !unreadId) return;
      if (!this.windowFocused || !this.isAtMaxBottom) return;
      const timer = setTimeout(() => messagesState.clearFirstUnread(id), 2000);
      return () => clearTimeout(timer);
    });
  }

  // Only user-driven scrolls dismiss the reaction picker. Programmatic ones
  // (new-message auto-scroll, resize re-pin) must not.
  markProgrammaticScroll(ms = 300) {
    this.#programmaticUntil = Date.now() + ms;
  }

  handleScroll = () => {
    if (Date.now() >= this.#programmaticUntil) this.#onUserScroll();
    if (!this.listEl || this.#scrollFrame) return;
    this.#scrollFrame = requestAnimationFrame(() => {
      this.#scrollFrame = 0;
      const el = this.listEl;
      if (!el) return;
      const cid = this.#data.contactId;
      const distFromBottom = el.scrollHeight - el.scrollTop - el.clientHeight;
      this.#setFlags(distFromBottom);
      if (cid && !this.#needInitialScroll && !this.jumping) this.#rememberPlace(cid, el);
      if (this.isAtMaxBottom && this.unreadCount > 0) this.unreadCount = 0;
      this.scheduleRead();
      this.updateUnreadBar();
      if (el.scrollTop < 300) void this.#loadOlder();
      if (distFromBottom < 300 && !messagesState.isNewestReached(cid)) void this.#loadNewer();
      this.updateActivePin();
    });
  };

  #rememberPlace(cid: string, el: HTMLElement) {
    if (this.isScrolledToBottom && messagesState.isNewestReached(cid)) {
      scrollMemory.delete(cid);
      return;
    }
    const top = el.getBoundingClientRect().top;
    for (const node of el.querySelectorAll<HTMLElement>('[data-msg-id]')) {
      const rect = node.getBoundingClientRect();
      if (rect.bottom <= top) continue;
      scrollMemory.set(cid, { id: node.dataset.msgId ?? '', offset: rect.top - top });
      return;
    }
  }

  #setFlags(distFromBottom: number) {
    this.isScrolledToBottom = Math.abs(distFromBottom) < 60;
    this.isAtMaxBottom = distFromBottom <= 2;
    this.farFromBottom = distFromBottom > 120;
  }

  #leaveBottom() {
    this.isScrolledToBottom = false;
    this.isAtMaxBottom = false;
    this.farFromBottom = true;
  }

  updateScrollFlags() {
    const el = this.listEl;
    if (!el) return;
    this.#setFlags(el.scrollHeight - el.scrollTop - el.clientHeight);
  }

  cancelScheduledRead() {
    if (!this.#readTimer) return;
    clearTimeout(this.#readTimer);
    this.#readTimer = null;
  }

  // Landing at the bottom isn't reading: an initial scroll, a jump or a send
  // all get you there without a message having been looked at. The dwell has
  // to elapse with the view still parked there and the window still focused.
  scheduleRead() {
    const id = this.#data.contactId;
    if (!id || !this.isAtMaxBottom || !this.windowFocused || this.#data.pendingUnread === 0) {
      this.cancelScheduledRead();
      return;
    }
    if (this.#readTimer) return;
    this.#readTimer = setTimeout(() => {
      this.#readTimer = null;
      if (id !== this.#data.contactId || !this.isAtMaxBottom || !this.windowFocused) return;
      messagesState.markRead(id);
    }, READ_DWELL_MS);
  }

  // The pin bar shows whichever pinned message you're currently reading: the
  // last one scrolled past (nearest above the anchor line), else the next one
  // coming up. Measured from already-rendered nodes: cheap, no extra listener.
  updateActivePin() {
    const el = this.listEl;
    const cid = this.#data.contactId;
    if (!el || !cid) return;
    const pins = messagesState.pinnedFor(cid);
    if (pins.length === 0) {
      if (this.activePinId !== null) this.activePinId = null;
      return;
    }
    const listTop = el.getBoundingClientRect().top;
    let above: string | null = null;
    let aboveTop = -Infinity;
    let below: string | null = null;
    let belowTop = Infinity;
    for (const m of pins) {
      const node = this.#nodeFor(m.id);
      if (!node) continue;
      const top = node.getBoundingClientRect().top - listTop;
      if (top <= PIN_ANCHOR) {
        if (top > aboveTop) {
          aboveTop = top;
          above = m.id;
        }
      } else if (top < belowTop) {
        belowTop = top;
        below = m.id;
      }
    }
    const next = above ?? below;
    if (next) {
      if (next !== this.activePinId) this.activePinId = next;
    } else if (this.activePinId && !pins.some((p) => p.id === this.activePinId)) {
      this.activePinId = null;
    }
  }

  // The separator is what tells you where the unread run starts, so once it
  // scrolls off the top the bar stands in for it.
  updateUnreadBar() {
    const el = this.listEl;
    if (!el || this.#data.unreadRunCount === 0 || !this.#data.firstUnreadId) {
      this.unreadBarShown = false;
      return;
    }
    const sep = el.querySelector<HTMLElement>('.unread-separator');
    if (!sep) {
      this.unreadBarShown = true;
      return;
    }
    this.unreadBarShown = sep.getBoundingClientRect().bottom < el.getBoundingClientRect().top;
  }

  #nodeFor(id: string): HTMLElement | null {
    const find = (selector: string) => this.listEl?.querySelector<HTMLElement>(selector) ?? null;
    return find(`[data-msg-id="${id}"]`) ?? find(`[data-stands-for~="${id}"]`);
  }

  async #loadAround(id: string): Promise<boolean> {
    const cid = this.#data.contactId;
    if (!cid) return false;
    this.jumping = true;
    const ok = await messagesState.loadAround(cid, id);
    await tick();
    this.jumping = false;
    return ok;
  }

  #scrollNodeToTop(node: HTMLElement) {
    const el = this.listEl;
    if (!el) return;
    const delta = node.getBoundingClientRect().top - el.getBoundingClientRect().top - 8;
    el.scrollTo({ top: el.scrollTop + delta, behavior: 'smooth' });
    this.#leaveBottom();
  }

  async jumpToUnread() {
    const firstUnreadId = this.#data.firstUnreadId;
    if (!firstUnreadId) return;
    let sep = this.listEl?.querySelector<HTMLElement>('.unread-separator');
    if (!sep) {
      if (!(await this.#loadAround(firstUnreadId))) return;
      sep = this.listEl?.querySelector<HTMLElement>('.unread-separator');
    }
    if (!sep) return;
    this.markProgrammaticScroll(600);
    this.#scrollNodeToTop(sep);
  }

  // Lands the pinned message just under the bar (not centered) so the
  // scroll-driven active pin resolves to it, keeping the bar in sync.
  async jumpToPinned(id: string) {
    let node = this.#nodeFor(id);
    if (!node) {
      if (!(await this.#loadAround(id))) {
        notifications.push(t('chat.conversation.messageNotFound'), 'info');
        return;
      }
      node = this.#nodeFor(id);
    }
    if (!node) return;
    this.#scrollNodeToTop(node);
    flash(node);
  }

  scrollToMessage(id: string): boolean {
    if (this.revealId !== id) {
      this.revealId = id;
      flushSync();
    }
    const node = this.#nodeFor(id);
    if (!node) return false;
    node.scrollIntoView({ behavior: 'smooth', block: 'center' });
    this.#leaveBottom();
    flash(node);
    return true;
  }

  jumpToMessage = async (id: string) => {
    if (this.scrollToMessage(id)) return;
    if ((await this.#loadAround(id)) && this.scrollToMessage(id)) return;
    notifications.push(t('chat.conversation.messageNotFound'), 'info');
  };

  jumpToEarliestDelayed = async () => {
    const cid = this.#data.contactId;
    if (!cid) return;
    const ids = messagesState.delayedUnseenFor(cid);
    if (ids.length === 0) return;
    const index = this.#data.messageIndex;
    const earliest = ids
      .map((id) => ({ id, ts: index.get(id)?.timestamp ?? Infinity }))
      .sort((a, b) => a.ts - b.ts)[0].id;
    if (!this.scrollToMessage(earliest) && (await this.#loadAround(earliest))) {
      this.scrollToMessage(earliest);
    }
    messagesState.markDelayedSeen(cid, earliest);
  };

  async #loadOlder() {
    const el = this.listEl;
    const cid = this.#data.contactId;
    if (this.loadingOlder || !el || messagesState.isOldestReached(cid)) return;
    this.loadingOlder = true;
    await this.#holdView(
      el,
      () => messagesState.loadOlder(cid),
      () => (this.loadingOlder = false)
    );
  }

  async #loadNewer() {
    const el = this.listEl;
    const cid = this.#data.contactId;
    if (this.loadingNewer || !el || messagesState.isNewestReached(cid)) return;
    this.loadingNewer = true;
    await this.#holdView(
      el,
      () => messagesState.loadNewer(cid),
      () => (this.loadingNewer = false)
    );
  }

  // A full window drops rows at one end as it gains them at the other, so the view
  // is held by a row that is still there. A group stands in for its rows while
  // they are unmounted, but its key changes when older messages join it.
  async #holdView(el: HTMLElement, load: () => Promise<number>, done: () => void) {
    const offsets = () => {
      const origin = el.getBoundingClientRect().top - el.scrollTop;
      const nodes = [...el.querySelectorAll<HTMLElement>('[data-msg-id], [data-gk]')];
      return new Map(
        nodes.map((n) => [
          n.dataset.msgId ?? `group:${n.dataset.gk}`,
          n.getBoundingClientRect().top - origin,
        ])
      );
    };
    const top = el.scrollTop;
    const before = [...offsets()];
    const added = await load();
    // The flag has to outlive this flush, or the rows are followed like new messages.
    await tick();
    done();
    if (added === 0) return;
    await tick();
    const after = offsets();
    const inView = before.findIndex(([, offset]) => offset >= top);
    const split = inView === -1 ? before.length : inView;
    const nearestFirst = [...before.slice(split), ...before.slice(0, split).reverse()];
    const anchor = nearestFirst.find(([key]) => after.has(key));
    if (!anchor) return;
    el.scrollTop = top + after.get(anchor[0])! - anchor[1];
    this.updateScrollFlags();
  }

  scrollToBottom(behavior: ScrollBehavior = 'auto') {
    const el = this.listEl;
    if (!el) return;
    this.markProgrammaticScroll();
    if (behavior === 'auto') el.scrollTop = el.scrollHeight;
    else el.scrollTo({ top: el.scrollHeight, behavior });
    this.unreadCount = 0;
    this.#setFlags(0);
    this.scheduleRead();
  }

  // Pins to the bottom across a few frames: late layout (images, avatars,
  // wrapped text) can grow the list after a single scroll would have landed.
  pinBottomFrames(frames: number) {
    const id = this.#data.contactId;
    let f = 0;
    const pin = () => {
      const el = this.listEl;
      if (!el || id !== this.#data.contactId) return;
      this.markProgrammaticScroll();
      el.scrollTop = el.scrollHeight;
      if (++f < frames) requestAnimationFrame(pin);
    };
    pin();
  }

  stickToBottom() {
    const el = this.listEl;
    if (!this.isScrolledToBottom || !el) return;
    this.markProgrammaticScroll();
    el.scrollTop = el.scrollHeight;
  }

  jumpToLatest = async () => {
    await this.returnToLiveTail();
    this.scrollToBottom('smooth');
  };

  // Reloading the newest page swaps the whole list; pinning to the bottom
  // synchronously (before paint) keeps it from flashing at the top first.
  async returnToLiveTail() {
    const cid = this.#data.contactId;
    if (messagesState.isNewestReached(cid)) return;
    this.jumping = true;
    await messagesState.loadFor(cid);
    await tick();
    const el = this.listEl;
    if (el) {
      el.scrollTop = el.scrollHeight;
      this.updateScrollFlags();
    }
    this.jumping = false;
  }

  markUnreadFrom(msg: MessageResponse) {
    messagesState.markUnreadFrom(msg.contactId, msg.id);
    this.#bottomAtMark = this.isAtMaxBottom;
    void haptics.impact('light');
  }

  // Forced: reading by hand has to override a conversation the user themselves
  // put back to unread. The separator goes with it, or the bar would linger.
  markCurrentRead = () => {
    const cid = this.#data.contactId;
    if (!cid) return;
    messagesState.markRead(cid, true);
    messagesState.clearFirstUnread(cid);
    this.#bottomAtMark = null;
    this.unreadBarShown = false;
    void haptics.impact('light');
  };

  #trackWindowFocus() {
    this.#hasFocus = document.hasFocus() && document.visibilityState === 'visible';
    const onFocus = () => (this.#hasFocus = document.visibilityState === 'visible');
    const onBlur = () => (this.#hasFocus = false);
    const onVisibility = () =>
      (this.#hasFocus = document.visibilityState === 'visible' && document.hasFocus());
    window.addEventListener('focus', onFocus);
    window.addEventListener('blur', onBlur);
    document.addEventListener('visibilitychange', onVisibility);
    return () => {
      window.removeEventListener('focus', onFocus);
      window.removeEventListener('blur', onBlur);
      document.removeEventListener('visibilitychange', onVisibility);
      if (this.#scrollFrame) cancelAnimationFrame(this.#scrollFrame);
    };
  }

  #enterChat() {
    const id = this.#data.contactId;
    if (!id) return;
    untrack(() => messagesState.enterChat(id));
    this.#bottomAtMark = null;
    this.revealId = null;
    // A pending jump scrolls to its target instead of the bottom. Untracked, or
    // consuming it would open the chat a second time.
    const wantJump = untrack(() => uiState.pendingMessageJump?.contactId === id);
    this.#needInitialScroll = !wantJump;
    this.jumping = wantJump;
    this.#settledId = null;
    // Read before the load: reaching the bottom while messages stream in can
    // mark them read, and the separator has to reflect the count on arrival.
    const unreadAtOpen = untrack(() => messagesState.unreadFor(id));
    this.#place = wantJump || unreadAtOpen > 0 ? null : (scrollMemory.get(id) ?? null);
    this.#seekingPlace = false;
    void untrack(() => this.#loadChat(id)).then(() => {
      if (id !== this.#data.contactId) return;
      this.#settledId = id;
      if (!wantJump && unreadAtOpen > 0 && !messagesState.firstUnreadFor(id)) {
        const list = messagesState.forContact(id);
        const idx = Math.max(0, list.length - unreadAtOpen);
        const first = list.slice(idx).find((m) => m.direction === 'received');
        if (first) messagesState.setFirstUnread(id, first.id);
      }
    });
    return () => messagesState.leaveChat(id);
  }

  // `loadFor` only brings back the newest page, and the view can have been left far above it.
  async #loadChat(id: string) {
    const place = this.#place;
    if (place) {
      let found = messagesState.forContact(id).some((m) => m.id === place.id);
      if (!found) {
        this.#seekingPlace = true;
        found = await messagesState.loadAround(id, place.id);
        if (id === this.#data.contactId) this.#seekingPlace = false;
      }
      if (found) {
        void messagesState.loadPinned(id);
        return;
      }
    }
    await messagesState.loadFor(id);
  }

  #followPendingJump() {
    const id = this.#data.contactId;
    const jump = uiState.pendingMessageJump;
    if (!id || jump?.contactId !== id) return;
    uiState.pendingMessageJump = null;
    void untrack(() => this.#jumpOnceLoaded(id, jump.messageId));
  }

  async #jumpOnceLoaded(id: string, messageId: string) {
    this.jumping = true;
    await messagesState.loadFor(id);
    await tick();
    if (id !== this.#data.contactId) return;
    await this.jumpToMessage(messageId);
    this.jumping = false;
  }

  #observeDelayed() {
    const cid = this.#data.contactId;
    const ids = cid ? messagesState.delayedUnseenFor(cid) : [];
    const el = this.listEl;
    if (!cid || ids.length === 0 || !el) return;
    const obs = new IntersectionObserver(
      (entries) => {
        for (const e of entries) {
          if (!e.isIntersecting) continue;
          const id = (e.target as HTMLElement).dataset.msgId;
          if (id) messagesState.markDelayedSeen(cid, id);
          obs.unobserve(e.target);
        }
      },
      { root: el, threshold: 0.5 }
    );
    for (const id of ids) {
      const node = this.#nodeFor(id);
      if (node) obs.observe(node);
    }
    return () => obs.disconnect();
  }

  #wireMarkdownLinks() {
    const el = this.listEl;
    if (!el) return;
    const onClick = (e: MouseEvent) => void handleMarkdownClick(e);
    const onAuxClick = (e: MouseEvent) => void handleMarkdownAuxClick(e);
    el.addEventListener('click', onClick);
    el.addEventListener('auxclick', onAuxClick);
    el.addEventListener('keydown', handleMarkdownKeydown);
    return () => {
      el.removeEventListener('click', onClick);
      el.removeEventListener('auxclick', onAuxClick);
      el.removeEventListener('keydown', handleMarkdownKeydown);
    };
  }

  // Re-pin to bottom when content grows (image loads, file progress) OR when
  // the list itself shrinks (mobile keyboard opening steals viewport height),
  // as long as the user was already at the bottom.
  #repinOnResize() {
    const el = this.listEl;
    if (!el) return;
    const ro = new ResizeObserver(() => {
      if (!this.isScrolledToBottom) return;
      this.markProgrammaticScroll();
      el.scrollTop = el.scrollHeight;
    });
    ro.observe(el);
    for (const child of Array.from(el.children)) ro.observe(child);
    const mo = new MutationObserver((mutations) => {
      for (const mut of mutations) {
        for (const node of mut.addedNodes) {
          if (node instanceof Element) ro.observe(node);
        }
        // ResizeObserver holds a strong reference to each observed target, so a
        // paginated conversation would retain every row it ever mounted.
        for (const node of mut.removedNodes) {
          if (node instanceof Element) ro.unobserve(node);
        }
      }
    });
    mo.observe(el, { childList: true });
    return () => {
      ro.disconnect();
      mo.disconnect();
    };
  }

  #followNewMessages() {
    const data = this.#data;
    const messages = data.messages;
    const len = messages.length;
    const lastId = len > 0 ? messages[len - 1].id : null;
    const firstId = len > 0 ? messages[0].id : null;
    const el = this.listEl;
    const record = () => {
      this.#prevLength = len;
      this.#prevLastId = lastId;
      this.#prevFirstId = firstId;
    };

    if (this.#needInitialScroll) {
      // Messages received while the chat was closed are here before its history,
      // which would load above them and push them out of view.
      const loaded =
        !this.#seekingPlace &&
        (messagesState.isLoaded(data.contactId) || this.#settledId === data.contactId);
      record();
      if (!loaded || len === 0 || !el) return;
      this.#needInitialScroll = false;
      // Position synchronously (DOM is already updated when this effect runs),
      // so the chat is at its spot on first paint: no visible top→bottom scroll.
      untrack(() => this.#placeInitially(el));
      return;
    }
    // Pagination / jumps reshape the list without a genuine new message.
    if (this.loadingOlder || this.loadingNewer || this.jumping) {
      record();
      return;
    }

    const prepended = this.#prevLength > 0 && firstId !== this.#prevFirstId;
    if (len > this.#prevLength && !prepended) {
      const diff = len - this.#prevLength;
      const tailChanged = lastId !== this.#prevLastId;
      void tick().then(() => {
        const lastMsg = messages[len - 1];
        const atBottom = this.isScrolledToBottom;
        // Pinning appends a pin line with direction 'sent', but it is not a
        // message the user just wrote. While reading history it must not pull
        // the view down, nor count as unread.
        if (lastMsg?.direction === 'sent' && lastMsg.pinDetails && !atBottom) return;
        if ((tailChanged && lastMsg?.direction === 'sent') || atBottom) {
          this.scrollToBottom(atBottom ? 'auto' : 'smooth');
          if (atBottom) {
            messagesState.trimToTail(data.contactId);
            requestAnimationFrame(() => this.pinBottomFrames(4));
          }
        } else {
          this.unreadCount += diff;
        }
      });
    }
    record();
  }

  #placeInitially(el: HTMLElement) {
    const data = this.#data;
    const place = this.#place;
    const row = place ? this.#nodeFor(place.id) : null;
    const sep = data.firstUnreadId ? el.querySelector<HTMLElement>('.unread-separator') : null;
    if (sep && data.unreadRunCount > UNREAD_TAIL_LIMIT) {
      sep.scrollIntoView({ block: 'center' });
      this.#leaveBottom();
    } else if (place && row && data.unreadRunCount === 0) {
      const at = row.getBoundingClientRect().top - el.getBoundingClientRect().top;
      el.scrollTop += at - place.offset;
      this.updateScrollFlags();
    } else {
      this.#setFlags(0);
      this.pinBottomFrames(5);
    }
  }
}

function flash(node: HTMLElement) {
  node.toggleAttribute('data-flash', true);
  setTimeout(() => node.toggleAttribute('data-flash', false), 1200);
}
