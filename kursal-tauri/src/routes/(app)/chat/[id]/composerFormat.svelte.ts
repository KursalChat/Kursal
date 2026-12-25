import { getCaretCoords } from '#lib/utils/caret.js';
import { readInsets } from '#lib/utils/android-insets.js';
import { clamp } from '#lib/utils/geometry.js';
import { viewport } from '#lib/state/viewport.svelte.js';
import { t } from '#lib/i18n/index.js';
import {
  enableNativeFormatMenu,
  disableNativeFormatMenu,
  onNativeFormat,
  type FormatAction,
} from '#lib/api/androidFormat.js';
import {
  computeWrap,
  computeCode,
  computeLink,
  applyTextEdit,
  type TextEdit,
} from '#lib/utils/markdown-edit.js';

const POPOVER_W = 224;
const POPOVER_H = 36;
const MARGIN = 8;

type Field = () => HTMLTextAreaElement | null;

export class ComposerFormat {
  visible = $state(false);
  sticky = $state(false);
  pos = $state<{ top: number; left: number } | null>(null);

  // Suppress selection-driven position updates while we are mid-edit so
  // the popover doesn't jump between execCommand's collapsed caret and
  // the re-selected inner range.
  applying = false;

  #field: Field;
  #host: () => HTMLElement | null;

  constructor(field: Field, host: () => HTMLElement | null) {
    this.#field = field;
    this.#host = host;

    $effect(() => {
      const onSel = () => {
        const el = this.#field();
        if (el && document.activeElement === el) this.update();
      };
      const onResize = () => {
        if (this.visible) this.positionAtSelection();
      };
      document.addEventListener('selectionchange', onSel);
      window.addEventListener('resize', onResize);
      return () => {
        document.removeEventListener('selectionchange', onSel);
        window.removeEventListener('resize', onResize);
      };
    });

    $effect(() => {
      const off = onNativeFormat(this.apply);
      return () => {
        off();
        disableNativeFormatMenu();
      };
    });
  }

  apply = (action: FormatAction) => {
    switch (action) {
      case 'bold':
        return this.wrap('**');
      case 'italic':
        return this.wrap('_');
      case 'strike':
        return this.wrap('~~');
      case 'code':
        return this.code();
      case 'spoiler':
        return this.wrap('||');
      case 'link':
        return this.link();
    }
  };

  runEdit = (edit: TextEdit) => {
    const el = this.#field();
    if (!el) return;
    this.applying = true;
    applyTextEdit(el, edit, () => {
      this.applying = false;
      // Single position update once selection is final.
      if (this.visible) this.positionAtSelection();
    });
  };

  replaceRange = (start: number, end: number, text: string, selStart: number, selEnd: number) => {
    this.runEdit({ start, end, text, selStart, selEnd });
  };

  wrap = (prefix: string, suffix: string = prefix) => {
    const el = this.#field();
    if (el) this.runEdit(computeWrap(el.value, el.selectionStart, el.selectionEnd, prefix, suffix));
  };

  code = () => {
    const el = this.#field();
    if (el) this.runEdit(computeCode(el.value, el.selectionStart, el.selectionEnd));
  };

  link = () => {
    const el = this.#field();
    if (el) this.runEdit(computeLink(el.value, el.selectionStart, el.selectionEnd));
  };

  // Toolbar presses keep the bar up so styles can stack on one selection.
  pick = (apply: () => void) => {
    this.sticky = true;
    apply();
  };

  hide() {
    this.visible = false;
    this.sticky = false;
  }

  // The bar is `position: fixed`, so clamping it to the viewport lets it slide
  // out of the chat column and over the sidebar, which paints on top of it.
  // Clamp to the composer's own box instead: it never leaves the chat column.
  #clampLeft(desired: number): number {
    const safe = readInsets();
    let min = safe.left + MARGIN;
    let max = window.innerWidth - safe.right - POPOVER_W - MARGIN;
    const host = this.#host()?.getBoundingClientRect();
    if (host) {
      min = Math.max(min, host.left);
      max = Math.min(max, host.right - POPOVER_W);
    }
    if (max < min) max = min;
    return clamp(desired, min, max);
  }

  positionAtSelection = () => {
    const el = this.#field();
    if (!el) {
      this.pos = null;
      return;
    }
    const coords = getCaretCoords(el, el.selectionStart);
    const left = this.#clampLeft(coords.left - POPOVER_W / 2);
    let top = coords.top - POPOVER_H - 6;
    if (top < MARGIN) top = coords.top + coords.height + 6;
    this.pos = { top, left };
  };

  #positionAt(x: number, y: number) {
    const left = this.#clampLeft(x - POPOVER_W / 2);
    let top = y - POPOVER_H - 6;
    if (top < MARGIN) top = y + 6;
    this.pos = { top, left };
  }

  update() {
    const el = this.#field();
    if (this.applying || !el) return;
    // On touch the OS selection menu owns the field, and the bar would cover it.
    if (document.activeElement !== el || viewport.touch) {
      if (!this.sticky) this.visible = false;
      return;
    }
    this.visible = el.selectionEnd > el.selectionStart || this.sticky;
    if (this.visible) this.positionAtSelection();
  }

  onContextMenu = (e: MouseEvent) => {
    if (viewport.touch) return;
    e.preventDefault();
    e.stopPropagation();
    this.sticky = true;
    this.visible = true;
    this.#field()?.focus();
    this.#positionAt(e.clientX, e.clientY);
  };

  // A left click moves the caret or starts a fresh selection, so an empty
  // selection should hide the bar again.
  onMouseDown = (e: MouseEvent) => {
    if (e.button === 0) this.sticky = false;
  };

  onSelect = () => {
    const el = this.#field();
    if (el && el.selectionEnd <= el.selectionStart) this.sticky = false;
    this.update();
  };

  onInput() {
    if (this.visible) requestAnimationFrame(this.positionAtSelection);
  }

  onFocus = () => {
    enableNativeFormatMenu({
      bold: t('chat.composer.formatBold'),
      italic: t('chat.composer.formatItalic'),
      strike: t('chat.composer.formatStrike'),
      code: t('chat.composer.formatCode'),
      spoiler: t('chat.composer.formatSpoiler'),
      link: t('chat.composer.formatLink'),
    });
  };

  onBlur = () => {
    disableNativeFormatMenu();
    setTimeout(() => {
      const el = this.#field();
      if (el && document.activeElement !== el) this.hide();
    }, 120);
  };
}
