import {
  loadEmojiIndex,
  searchEmojis,
  applyTone,
  getTone,
  type EmojiIndex,
} from '#lib/emoji/index.js';
import { getCaretCoords } from '#lib/utils/caret.js';
import { readInsets } from '#lib/utils/android-insets.js';

// Starts with a letter or +, so ":-p" and ":45" stay as typed.
const SC_RE = /(^|\s):([a-z+][a-z0-9_+\-]+)$/;
// A completed :shortcode: token (closing colon typed) → replace instantly.
const SC_CLOSE_RE = /(^|\s):([a-z0-9_+\-]+):$/;
const SC_TRIGGER_RE = /(^|\s):[a-z0-9_+\-]*:?$/;
const POP_W = 220;
const MARGIN = 8;

type Replace = (start: number, end: number, text: string, selStart: number, selEnd: number) => void;

export class Shortcodes {
  #field: () => HTMLTextAreaElement | null;
  #replace: Replace;
  #index = $state.raw<EmojiIndex | null>(null);
  #loading = false;

  query = $state<string | null>(null);
  selected = $state(0);
  pos = $state<{ bottom: number; left: number } | null>(null);
  items = $derived(
    this.query && this.#index ? searchEmojis(this.#index.flat, this.query).slice(0, 8) : []
  );

  constructor(field: () => HTMLTextAreaElement | null, replace: Replace) {
    this.#field = field;
    this.#replace = replace;
  }

  get open(): boolean {
    return !!this.query && this.items.length > 0;
  }

  #ensureIndex() {
    if (this.#index || this.#loading) return;
    this.#loading = true;
    void loadEmojiIndex().then((index) => {
      this.#index = index;
      this.#loading = false;
    });
  }

  #swap(tokenLength: number, emoji: string) {
    const el = this.#field();
    if (!el) return;
    const caret = el.selectionStart;
    const start = caret - tokenLength;
    this.#replace(start, caret, emoji, start + emoji.length, start + emoji.length);
    this.query = null;
  }

  pick = (emoji: string) => {
    if (this.query !== null) this.#swap(this.query.length + 1, emoji);
  };

  // Returns true when the input was a finished `:name:` that got swapped out.
  onInput(): boolean {
    const el = this.#field();
    if (!el) return false;
    const before = el.value.slice(0, el.selectionStart);

    if (SC_TRIGGER_RE.test(before)) this.#ensureIndex();

    const exact = SC_CLOSE_RE.exec(before);
    const hit = exact && this.#index?.byShortcode.get(exact[2]);
    if (exact && hit) {
      this.#swap(exact[2].length + 2, applyTone(hit, getTone()));
      return true;
    }

    const m = SC_RE.exec(before);
    if (!m) {
      this.query = null;
      return false;
    }
    this.query = m[2];
    this.selected = 0;
    const coords = getCaretCoords(el, el.selectionStart);
    const safe = readInsets();
    const maxLeft = window.innerWidth - safe.right - POP_W - MARGIN;
    // Anchored above the caret line so it grows upward: the composer sits at the screen bottom.
    this.pos = {
      bottom: window.innerHeight - coords.top + 8,
      left: Math.max(safe.left + MARGIN, Math.min(coords.left, maxLeft)),
    };
    return false;
  }

  onKeydown(e: KeyboardEvent): boolean {
    if (!this.open) return false;
    const n = this.items.length;
    if (e.key === 'ArrowDown') this.selected = (this.selected + 1) % n;
    else if (e.key === 'ArrowUp') this.selected = (this.selected - 1 + n) % n;
    else if (e.key === 'Enter' || e.key === 'Tab') {
      const item = this.items[this.selected];
      if (item) this.pick(applyTone(item, getTone()));
    } else if (e.key === 'Escape') this.query = null;
    else return false;
    e.preventDefault();
    return true;
  }
}
