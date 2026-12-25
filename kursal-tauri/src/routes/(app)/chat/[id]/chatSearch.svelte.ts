import { log } from '#lib/utils/log.js';
import { searchMessages } from '#lib/api/messages.js';
import { pushLayer } from '#lib/state/overlays.svelte.js';
import type { ChatData } from './chatData.svelte';
import type { ChatScroll } from './chatScroll.svelte';

const DEBOUNCE_MS = 200;
const MAX_RESULTS = 200;

export class ChatSearch {
  open = $state(false);
  query = $state('');
  matchIds = $state<string[]>([]);
  matchPos = $state(0);
  searching = $state(false);

  term = $derived(this.open ? this.query : '');

  #seq = 0;
  #scroll: ChatScroll;

  constructor(data: ChatData, scroll: ChatScroll) {
    this.#scroll = scroll;

    $effect(() => {
      if (!this.open) return;
      return pushLayer({ escape: false, onClose: this.close }).pop;
    });

    // The page outlives a chat switch, and a search belongs to the chat it was typed in.
    $effect(() => {
      void data.contactId;
      return this.close;
    });

    $effect(() => {
      const q = this.query.trim();
      const id = data.contactId;
      const seq = ++this.#seq;
      this.searching = !!q && !!id;
      if (!q || !id) {
        this.matchIds = [];
        this.matchPos = 0;
        return;
      }
      const handle = setTimeout(async () => {
        try {
          const results = await searchMessages(id, q, MAX_RESULTS);
          if (seq !== this.#seq || id !== data.contactId) return;
          this.matchIds = results.map((m) => m.id);
          this.matchPos = 0;
          if (this.matchIds.length) void scroll.jumpToMessage(this.matchIds[0]);
        } catch (e) {
          log.error('Message search failed:', e);
        } finally {
          if (seq === this.#seq) this.searching = false;
        }
      }, DEBOUNCE_MS);
      return () => clearTimeout(handle);
    });
  }

  show = () => {
    this.open = true;
  };

  close = () => {
    this.open = false;
    this.query = '';
    this.matchIds = [];
    this.matchPos = 0;
  };

  toggle() {
    if (this.open) this.close();
    else this.show();
  }

  #step(delta: number) {
    const n = this.matchIds.length;
    if (!n) return;
    this.matchPos = (this.matchPos + delta + n) % n;
    void this.#scroll.jumpToMessage(this.matchIds[this.matchPos]);
  }

  next = () => this.#step(1);
  prev = () => this.#step(-1);
}
