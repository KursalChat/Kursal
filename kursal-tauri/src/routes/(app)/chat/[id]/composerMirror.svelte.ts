import { highlightFence } from '#lib/utils/highlight.js';
import { fenceRanges } from '#lib/utils/markdown-edit.js';

const PANEL_PAD = 3;

// The textarea paints nothing (its text is transparent); this mirror is what the user reads.
export class FenceMirror {
  #text: () => string;
  #field: () => HTMLTextAreaElement | null;

  el = $state<HTMLDivElement | null>(null);
  codeBlocks = $state<{ top: number; height: number }[]>([]);

  segments = $derived.by(() => {
    const text = this.#text();
    const out: Array<{ code: boolean; content: string }> = [];
    let pos = 0;
    for (const range of fenceRanges(text)) {
      if (range.start > pos) out.push({ code: false, content: text.slice(pos, range.start) });
      // A block open at the caret ends on an empty line, which has no rect of its
      // own; the zero-width space gives the panel one to cover.
      const tail = range.end >= text.length ? '\u200b' : '';
      out.push({ code: true, content: highlightFence(text.slice(range.start, range.end)) + tail });
      pos = range.end;
    }
    if (pos < text.length || out.length === 0) {
      out.push({ code: false, content: text.slice(pos) + '\u200b' });
    }
    return out;
  });

  constructor(text: () => string, field: () => HTMLTextAreaElement | null) {
    this.#text = text;
    this.#field = field;

    $effect(() => {
      void this.#text();
      const frame = requestAnimationFrame(this.measure);
      return () => cancelAnimationFrame(frame);
    });

    // The field also changes size without the text changing: window resize, the
    // parent growing it a line.
    $effect(() => {
      const el = this.#field();
      if (!el) return;
      const observer = new ResizeObserver(() => this.measure());
      observer.observe(el);
      return () => observer.disconnect();
    });
  }

  sync = () => {
    const field = this.#field();
    if (!field || !this.el) return;
    this.el.style.width = `${field.clientWidth}px`;
    this.el.style.height = `${field.clientHeight}px`;
    this.el.scrollTop = field.scrollTop;
  };

  // A fenced span wraps over several lines, so its panel spans the outermost
  // rects, and the panels are drawn under the mirror's own text.
  measure = () => {
    this.sync();
    const mirror = this.el;
    if (!mirror) {
      this.codeBlocks = [];
      return;
    }
    const base = mirror.getBoundingClientRect();
    const next: { top: number; height: number }[] = [];
    mirror.querySelectorAll('.mirror-code').forEach((node) => {
      const rects = node.getClientRects();
      if (rects.length === 0) return;
      let top = Infinity;
      let bottom = -Infinity;
      for (const rect of rects) {
        top = Math.min(top, rect.top);
        bottom = Math.max(bottom, rect.bottom);
      }
      next.push({
        top: top - base.top + mirror.scrollTop - PANEL_PAD,
        height: bottom - top + PANEL_PAD * 2,
      });
    });
    this.codeBlocks = next;
  };
}
