<script lang="ts">
  import { tick } from 'svelte';
  import {
    Send,
    X,
    Paperclip,
    Smile,
    Bold,
    Italic,
    Strikethrough,
    Code,
    EyeOff,
    Link,
  } from '@lucide/svelte';
  import { t } from '#lib/i18n/index.js';
  import Spinner from '#lib/components/Spinner.svelte';
  import EmojiPicker from '#lib/components/EmojiPicker.svelte';
  import ShortcodeAutocomplete from './ShortcodeAutocomplete.svelte';
  import {
    loadEmojiIndex,
    searchEmojis,
    applyTone,
    getTone,
    type EmojiIndex,
  } from '#lib/emoji/index.js';
  import { readInsets } from '#lib/utils/android-insets.js';
  import { getCaretCoords } from '#lib/utils/caret.js';
  import { highlightFence } from '#lib/utils/highlight.js';
  import { clamp } from '#lib/utils/geometry.js';
  import {
    computeWrap,
    computeCode,
    computeLink,
    computeIndent,
    fenceRanges,
    openFenceAt,
    applyTextEdit,
    type TextEdit,
  } from '#lib/utils/markdown-edit.js';
  import type { ContactResponse } from '#lib/types.js';

  interface Props {
    contact: ContactResponse;
    terminated: boolean;
    inputText: string;
    sending: boolean;
    isCoarsePointer: boolean;
    replyingPreview: string;
    editingPreview: string;
    replyActive: boolean;
    editActive: boolean;
    onSend: () => void;
    onAttach: () => void;
    onInput: () => void;
    onCancelReply: () => void;
    onCancelEdit: () => void;
    onEditLast: () => void;
    onOpenProfile: () => void;
    onPasteImage: (data: { bytes: Uint8Array; ext: string }) => void;
    onPasteLongText: (text: string) => void;
    composerEl?: HTMLTextAreaElement | null;
  }

  let {
    contact,
    terminated,
    inputText = $bindable(),
    sending,
    isCoarsePointer,
    replyingPreview,
    editingPreview,
    replyActive,
    editActive,
    onSend,
    onAttach,
    onInput,
    onCancelReply,
    onCancelEdit,
    onEditLast,
    onOpenProfile,
    onPasteImage,
    onPasteLongText,
    composerEl = $bindable(null),
  }: Props = $props();

  const MAX_MESSAGE_LENGTH = 10000;
  const nearLimit = $derived(inputText.length > MAX_MESSAGE_LENGTH - 500);
  let showEmoji = $state(false);
  let emojiBtnEl = $state<HTMLButtonElement | null>(null);
  let emojiBtnRect = $state<DOMRect | null>(null);
  let formatBarVisible = $state(false);
  let stickyFormatBar = $state(false);
  let popoverPos = $state<{ top: number; left: number } | null>(null);
  let composerRootEl = $state<HTMLDivElement | null>(null);

  // Picker lives in a fixed layer (escapes the composer's backdrop-filter
  // clipping) and anchors by its BOTTOM edge above the button, so shrinking
  // (fewer search results) collapses it upward, staying glued to the button.
  const EMOJI_PICKER_W = 352;
  const emojiPickerPos = $derived.by(
    (): {
      top?: number;
      bottom?: number;
      left: number;
    } | null => {
      if (!emojiBtnRect) return null;
      const r = emojiBtnRect;
      const margin = 8;
      const vw = window.innerWidth;
      // Use the visual viewport height so the picker stays above an open
      // on-screen keyboard instead of being anchored behind it.
      const vh = window.visualViewport?.height ?? window.innerHeight;
      let left = r.left;
      left = Math.max(margin, Math.min(left, vw - EMOJI_PICKER_W - margin));
      const spaceAbove = r.top - margin * 2;
      if (spaceAbove >= 220) {
        return { bottom: vh - (r.top - margin), left };
      }
      return { top: r.bottom + margin, left };
    }
  );

  // The geometry above is measured against the raw viewport, so a display
  // cutout or a gesture bar is clamped back in here.
  function emojiLayerStyle(pos: { top?: number; bottom?: number; left: number }): string {
    const vertical =
      pos.bottom !== undefined
        ? `bottom:max(${pos.bottom}px, calc(var(--safe-bottom) + 8px));`
        : `top:max(${pos.top}px, calc(var(--safe-top) + 8px));`;
    const minLeft = 'calc(var(--safe-left) + 8px)';
    const maxLeft = `max(${minLeft}, calc(100% - var(--safe-right) - ${EMOJI_PICKER_W + 8}px))`;
    return `${vertical}left:clamp(${minLeft}, ${pos.left}px, ${maxLeft});`;
  }

  function toggleEmoji(e: MouseEvent) {
    if (showEmoji) {
      showEmoji = false;
      return;
    }
    emojiBtnRect = (e.currentTarget as HTMLElement).getBoundingClientRect();
    showEmoji = true;
    // On touch devices the keyboard would otherwise cover the picker; dismiss
    // it so the picker takes the space where the keyboard was.
    if (isCoarsePointer) composerEl?.blur();
  }

  // While the picker is open, re-anchor it to the button whenever the visual
  // viewport changes size (the keyboard finishing its open/close animation
  // moves the composer), so it never ends up floating away from the button.
  $effect(() => {
    if (!showEmoji) return;
    const vv = window.visualViewport;
    const reanchor = () => {
      if (emojiBtnEl) emojiBtnRect = emojiBtnEl.getBoundingClientRect();
    };
    vv?.addEventListener('resize', reanchor);
    vv?.addEventListener('scroll', reanchor);
    return () => {
      vv?.removeEventListener('resize', reanchor);
      vv?.removeEventListener('scroll', reanchor);
    };
  });

  // Keep the whole index object referenced
  let scIndex = $state.raw<EmojiIndex | null>(null);
  let scLoading = false;

  function ensureEmojiIndex() {
    if (scIndex || scLoading) return;
    scLoading = true;
    loadEmojiIndex().then((i) => {
      scIndex = i;
      scLoading = false;
    });
  }

  let shortcodeQuery = $state<string | null>(null);
  let scSelected = $state(0);
  let scPos = $state<{ bottom: number; left: number } | null>(null);
  const scItems = $derived(
    shortcodeQuery && scIndex ? searchEmojis(scIndex.flat, shortcodeQuery).slice(0, 8) : []
  );

  function acceptShortcode() {
    const item = scItems[scSelected];
    if (!item || !composerEl) return;
    const caret = composerEl.selectionStart;
    const start = caret - (shortcodeQuery!.length + 1);
    const u = applyTone(item, getTone());
    replaceRange(start, caret, u, start + u.length, start + u.length);
    shortcodeQuery = null;
  }
  let composing = $state(false);

  let mirrorEl = $state<HTMLDivElement | null>(null);
  let codeBlocks = $state<{ top: number; height: number }[]>([]);

  const ranges = $derived(fenceRanges(inputText));

  // The textarea paints nothing (its text is transparent); this is what the user reads.
  const segments = $derived.by(() => {
    const out: Array<{ code: boolean; content: string }> = [];
    let pos = 0;
    for (const range of ranges) {
      if (range.start > pos) out.push({ code: false, content: inputText.slice(pos, range.start) });
      // A block open at the caret ends on an empty line, which has no rect of its
      // own; the zero-width space gives the panel one to cover.
      const tail = range.end >= inputText.length ? '\u200b' : '';
      out.push({
        code: true,
        content: highlightFence(inputText.slice(range.start, range.end)) + tail,
      });
      pos = range.end;
    }
    if (pos < inputText.length || out.length === 0) {
      out.push({ code: false, content: inputText.slice(pos) + '\u200b' });
    }
    return out;
  });

  const PANEL_PAD = 3;

  function syncMirror() {
    if (!composerEl || !mirrorEl) return;
    mirrorEl.style.width = `${composerEl.clientWidth}px`;
    mirrorEl.style.height = `${composerEl.clientHeight}px`;
    mirrorEl.scrollTop = composerEl.scrollTop;
  }

  // A fenced span wraps over several lines, so its panel spans the outermost
  // rects, and the panels are drawn under the mirror's own text.
  function measureCodeBlocks() {
    syncMirror();
    if (!mirrorEl) {
      codeBlocks = [];
      return;
    }

    const base = mirrorEl.getBoundingClientRect();
    const next: { top: number; height: number }[] = [];

    mirrorEl.querySelectorAll('.mirror-code').forEach((node) => {
      const rects = node.getClientRects();
      if (rects.length === 0) return;

      let top = Infinity;
      let bottom = -Infinity;
      for (const rect of rects) {
        top = Math.min(top, rect.top);
        bottom = Math.max(bottom, rect.bottom);
      }
      next.push({
        top: top - base.top + mirrorEl!.scrollTop - PANEL_PAD,
        height: bottom - top + PANEL_PAD * 2,
      });
    });

    codeBlocks = next;
  }

  $effect(() => {
    void inputText;
    const frame = requestAnimationFrame(measureCodeBlocks);
    return () => cancelAnimationFrame(frame);
  });

  // The field also changes size without the text changing: window resize, the
  // sidebar opening, the parent growing it a line.
  $effect(() => {
    if (!composerEl) return;
    const observer = new ResizeObserver(() => measureCodeBlocks());
    observer.observe(composerEl);
    return () => observer.disconnect();
  });

  // Suppress selection-driven position updates while we are mid-edit so
  // the popover doesn't jump between execCommand's collapsed caret and
  // the re-selected inner range.
  let isApplyingFormat = false;

  function runEdit(edit: TextEdit) {
    if (!composerEl) return;
    isApplyingFormat = true;
    applyTextEdit(composerEl, edit, () => {
      isApplyingFormat = false;
      // Single position update once selection is final.
      if (formatBarVisible) positionPopoverAtSelection();
    });
  }

  function replaceRange(
    start: number,
    end: number,
    text: string,
    selStart: number,
    selEnd: number
  ) {
    runEdit({ start, end, text, selStart, selEnd });
  }

  function applyWrap(prefix: string, suffix: string = prefix) {
    if (!composerEl) return;
    const el = composerEl;
    runEdit(computeWrap(el.value, el.selectionStart, el.selectionEnd, prefix, suffix));
  }

  function applyCode() {
    if (!composerEl) return;
    const el = composerEl;
    runEdit(computeCode(el.value, el.selectionStart, el.selectionEnd));
  }

  function applyLink() {
    if (!composerEl) return;
    const el = composerEl;
    runEdit(computeLink(el.value, el.selectionStart, el.selectionEnd));
  }

  const POPOVER_W = 224;
  const POPOVER_H = 36;

  // The bar is `position: fixed`, so clamping it to the viewport lets it slide
  // out of the chat column and over the sidebar, which paints on top of it.
  // Clamp to the composer's own box instead: it never leaves the chat column.
  function clampPopoverLeft(desired: number): number {
    const margin = 8;
    const safe = readInsets();
    let min = safe.left + margin;
    let max = window.innerWidth - safe.right - POPOVER_W - margin;
    const host = composerRootEl?.getBoundingClientRect();
    if (host) {
      min = Math.max(min, host.left);
      max = Math.min(max, host.right - POPOVER_W);
    }
    if (max < min) max = min;
    return clamp(desired, min, max);
  }

  function positionPopoverAtSelection() {
    if (!composerEl) {
      popoverPos = null;
      return;
    }
    const start = composerEl.selectionStart;
    const coords = getCaretCoords(composerEl, start);
    const margin = 8;
    const left = clampPopoverLeft(coords.left - POPOVER_W / 2);
    let top = coords.top - POPOVER_H - 6;
    if (top < margin) top = coords.top + coords.height + 6;
    popoverPos = { top, left };
  }

  function positionPopoverAt(x: number, y: number) {
    const margin = 8;
    const left = clampPopoverLeft(x - POPOVER_W / 2);
    let top = y - POPOVER_H - 6;
    if (top < margin) top = y + 6;
    popoverPos = { top, left };
  }

  function handleFormatClick(prefix: string, suffix: string = prefix) {
    stickyFormatBar = true;
    applyWrap(prefix, suffix);
  }

  function handleCodeClick() {
    stickyFormatBar = true;
    applyCode();
  }

  function handleLinkClick() {
    stickyFormatBar = true;
    applyLink();
  }

  function updateFormatBar() {
    if (isApplyingFormat) return;
    if (!composerEl) return;
    if (document.activeElement !== composerEl) {
      if (!stickyFormatBar) formatBarVisible = false;
      return;
    }
    const has = composerEl.selectionEnd > composerEl.selectionStart;
    formatBarVisible = has || stickyFormatBar;
    if (formatBarVisible) positionPopoverAtSelection();
  }

  async function handlePaste(e: ClipboardEvent) {
    const items = e.clipboardData?.items;
    if (!items) return;
    for (const it of items) {
      if (it.type.startsWith('image/')) {
        e.preventDefault();
        const blob = it.getAsFile();
        if (!blob) return;
        const bytes = new Uint8Array(await blob.arrayBuffer());
        const ext = it.type.split('/')[1] || 'png';
        onPasteImage({ bytes, ext });
        return;
      }
    }

    const text = e.clipboardData?.getData('text/plain') ?? '';
    if (!text) return;
    const selLen = composerEl ? composerEl.selectionEnd - composerEl.selectionStart : 0;
    if (inputText.length - selLen + text.length <= MAX_MESSAGE_LENGTH) return;
    e.preventDefault();
    onPasteLongText(text);
  }

  function handleKeydown(e: KeyboardEvent) {
    if (shortcodeQuery && scItems.length) {
      if (e.key === 'ArrowDown') {
        e.preventDefault();
        scSelected = (scSelected + 1) % scItems.length;
        return;
      }
      if (e.key === 'ArrowUp') {
        e.preventDefault();
        scSelected = (scSelected - 1 + scItems.length) % scItems.length;
        return;
      }
      if (e.key === 'Enter' || e.key === 'Tab') {
        e.preventDefault();
        acceptShortcode();
        return;
      }
      if (e.key === 'Escape') {
        e.preventDefault();
        shortcodeQuery = null;
        return;
      }
    }

    if (e.key === 'Tab' && composerEl && !e.metaKey && !e.ctrlKey && !e.altKey) {
      const { value, selectionStart, selectionEnd } = composerEl;
      if (openFenceAt(value, selectionStart)) {
        e.preventDefault();
        runEdit(computeIndent(value, selectionStart, selectionEnd, e.shiftKey));
        return;
      }
    }

    if (e.key === 'ArrowUp' && inputText === '' && !shortcodeQuery && !editActive && !replyActive) {
      e.preventDefault();
      onEditLast();
      return;
    }

    if (e.key === 'Escape') {
      if (showEmoji) {
        showEmoji = false;
        return;
      }
      if (formatBarVisible) {
        formatBarVisible = false;
        stickyFormatBar = false;
        return;
      }
      if (replyActive) {
        e.preventDefault();
        onCancelReply();
        return;
      }
      if (editActive) {
        e.preventDefault();
        onCancelEdit();
        return;
      }
    }

    const meta = e.metaKey || e.ctrlKey;
    if (meta && !e.altKey) {
      const key = e.key.toLowerCase();
      if (e.shiftKey) {
        if (key === 'x') {
          e.preventDefault();
          applyWrap('~~');
          return;
        }
        if (key === 'p') {
          e.preventDefault();
          applyWrap('||');
          return;
        }
        if (key === 'k') {
          e.preventDefault();
          applyLink();
          return;
        }
      } else {
        if (key === 'b') {
          e.preventDefault();
          applyWrap('**');
          return;
        }
        if (key === 'i') {
          e.preventDefault();
          applyWrap('_');
          return;
        }
        if (key === 'e') {
          e.preventDefault();
          applyCode();
          return;
        }
      }
    }

    if (e.key === 'Enter' && !e.shiftKey && !isCoarsePointer && !shortcodeQuery) {
      // Inside a block Enter is a newline; ⌘/Ctrl+Enter is the way out.
      if (composerEl && !e.metaKey && !e.ctrlKey) {
        if (openFenceAt(composerEl.value, composerEl.selectionStart)) return;
      }
      e.preventDefault();
      onSend();
    }
  }

  function handleSendClick() {
    onSend();
    composerEl?.focus();
  }

  function handleEmojiSelect(emoji: string, keepOpen: boolean) {
    inputText += emoji;
    if (keepOpen) return;
    showEmoji = false;
    tick().then(() => composerEl?.focus());
  }

  function handleContextMenu(e: MouseEvent) {
    e.preventDefault();
    e.stopPropagation();
    stickyFormatBar = true;
    formatBarVisible = true;
    composerEl?.focus();
    positionPopoverAt(e.clientX, e.clientY);
  }

  function handleMouseDown(e: MouseEvent) {
    // Left click in textarea = user is moving caret / starting fresh selection.
    // Drop the sticky flag so an empty selection actually hides the bar.
    if (e.button === 0) stickyFormatBar = false;
  }

  function handleSelect() {
    if (composerEl) {
      const has = composerEl.selectionEnd > composerEl.selectionStart;
      if (!has) stickyFormatBar = false;
    }
    updateFormatBar();
  }

  const SC_RE = /(^|\s):([a-z0-9_+\-]{2,})$/;
  // A completed :shortcode: token (closing colon typed) → replace instantly.
  const SC_CLOSE_RE = /(^|\s):([a-z0-9_+\-]+):$/;
  const SC_TRIGGER_RE = /(^|\s):[a-z0-9_+\-]*:?$/;

  function handleInput() {
    onInput();
    if (isApplyingFormat) return;
    if (formatBarVisible) {
      requestAnimationFrame(positionPopoverAtSelection);
    }
    if (!composerEl) return;
    const before = composerEl.value.slice(0, composerEl.selectionStart);

    if (SC_TRIGGER_RE.test(before)) ensureEmojiIndex();

    // Exact `:name:` → emoji
    const exact = SC_CLOSE_RE.exec(before);
    if (exact && scIndex) {
      const hit = scIndex.byShortcode.get(exact[2]);
      if (hit) {
        const caret = composerEl.selectionStart;
        const start = caret - (exact[2].length + 2); // include both colons
        const u = applyTone(hit, getTone());
        replaceRange(start, caret, u, start + u.length, start + u.length);
        shortcodeQuery = null;
        return;
      }
    }

    const m = SC_RE.exec(before);
    if (m) {
      const q = m[2];
      shortcodeQuery = q;
      scSelected = 0;
      const coords = getCaretCoords(composerEl, composerEl.selectionStart);
      const popW = 220;
      const margin = 8;
      const safe = readInsets();
      const maxLeft = window.innerWidth - safe.right - popW - margin;
      const left = Math.max(safe.left + margin, Math.min(coords.left, maxLeft));
      // Anchor the popup ABOVE the caret line so it grows upward and never
      // clips off the bottom of the viewport (the composer sits at screen bottom).
      const bottom = window.innerHeight - coords.top + 8;
      scPos = { bottom, left };
    } else {
      shortcodeQuery = null;
    }
  }

  function handleBlur() {
    setTimeout(() => {
      if (!composerEl) return;
      if (document.activeElement !== composerEl) {
        formatBarVisible = false;
        stickyFormatBar = false;
      }
    }, 120);
  }

  $effect(() => {
    function onSel() {
      if (!composerEl) return;
      if (document.activeElement !== composerEl) return;
      updateFormatBar();
    }
    function onResize() {
      if (formatBarVisible) positionPopoverAtSelection();
    }
    document.addEventListener('selectionchange', onSel);
    window.addEventListener('resize', onResize);
    return () => {
      document.removeEventListener('selectionchange', onSel);
      window.removeEventListener('resize', onResize);
    };
  });
</script>

<div class="composer" bind:this={composerRootEl}>
  {#if contact.blocked}
    <div class="blocked-bar">
      <span>{t('chat.composer.blocked')}</span>
      <button class="blocked-link" onclick={onOpenProfile}>{t('chat.composer.manage')}</button>
    </div>
  {:else if terminated}
    <div class="blocked-bar">
      <span>{t('chat.composer.terminated', { name: contact.displayName })}</span>
      <button class="blocked-link" onclick={onOpenProfile}>{t('chat.composer.manage')}</button>
    </div>
  {:else}
    {#if replyActive}
      <div class="composer-context">
        <span class="ctx-bar"></span>
        <div class="ctx-body">
          <span class="ctx-label">{t('chat.composer.contextReplying')}</span>
          <span class="ctx-preview">{replyingPreview}</span>
        </div>
        <button
          class="ctx-cancel"
          onclick={onCancelReply}
          aria-label={t('chat.composer.cancelReplyAriaLabel')}
          disabled={sending}
        >
          <X size={14} />
        </button>
      </div>
    {:else if editActive}
      <div class="composer-context editing">
        <span class="ctx-bar"></span>
        <div class="ctx-body">
          <span class="ctx-label">{t('chat.composer.contextEditing')}</span>
          <span class="ctx-preview">{editingPreview}</span>
        </div>
        <button
          class="ctx-cancel"
          onclick={onCancelEdit}
          aria-label={t('chat.composer.cancelEditAriaLabel')}
          disabled={sending}
        >
          <X size={14} />
        </button>
      </div>
    {/if}

    <div class="composer-row">
      <button
        class="composer-btn"
        title={t('chat.composer.attachFile')}
        aria-label={t('chat.composer.attachFile')}
        onclick={onAttach}
        disabled={sending}
      >
        <Paperclip size={18} />
      </button>

      <div class="emoji-compose-anchor">
        <button
          bind:this={emojiBtnEl}
          class="composer-btn"
          title={t('chat.composer.emoji')}
          aria-label={t('chat.composer.emoji')}
          onmousedown={(e) => e.stopPropagation()}
          onclick={toggleEmoji}
          disabled={sending}
        >
          <Smile size={18} />
        </button>
      </div>

      <div class="input-stack" class:composing>
        <div class="input-mirror" bind:this={mirrorEl} aria-hidden="true">
          {#each codeBlocks as block, i (i)}
            <div class="code-panel" style="top: {block.top}px; height: {block.height}px"></div>
          {/each}
          <span class="mirror-text"
            >{#each segments as segment, i (i)}{#if segment.code}<span class="mirror-code"
                  >{@html segment.content}</span
                >{:else}{segment.content}{/if}{/each}</span
          >
        </div>
        <textarea
          bind:this={composerEl}
          bind:value={inputText}
          oninput={handleInput}
          onkeydown={handleKeydown}
          oncontextmenu={handleContextMenu}
          onmousedown={handleMouseDown}
          onselect={handleSelect}
          onscroll={syncMirror}
          onblur={handleBlur}
          onpaste={handlePaste}
          oncompositionstart={() => (composing = true)}
          oncompositionend={() => (composing = false)}
          placeholder={editActive
            ? t('chat.composer.placeholderEditing')
            : replyActive
              ? t('chat.composer.placeholderReplying')
              : t('chat.composer.placeholder', { name: contact.displayName })}
          rows="1"
          disabled={sending}></textarea>
      </div>

      {#if nearLimit}
        <span class="char-count" class:over={inputText.length > MAX_MESSAGE_LENGTH}
          >{MAX_MESSAGE_LENGTH - inputText.length}</span
        >
      {/if}

      <button
        class="send-btn"
        class:ready={!!inputText.trim() && !sending}
        onmousedown={(e) => e.preventDefault()}
        onclick={handleSendClick}
        disabled={!inputText.trim() || sending}
        aria-label={t('chat.composer.sendAriaLabel')}
      >
        {#if sending}
          <Spinner size={16} color="#fff" />
        {:else}
          <Send size={16} />
        {/if}
      </button>
    </div>
  {/if}
</div>

{#if showEmoji}
  <div
    class="emoji-compose-layer"
    style={emojiPickerPos
      ? emojiLayerStyle(emojiPickerPos)
      : `bottom:calc(84px + var(--safe-bottom));left:calc(8px + var(--safe-left));`}
  >
    <EmojiPicker
      onSelect={handleEmojiSelect}
      onClose={() => (showEmoji = false)}
      autoFocus={!isCoarsePointer}
    />
  </div>
{/if}

{#if shortcodeQuery && scItems.length && scPos}
  <ShortcodeAutocomplete
    items={scItems}
    bottom={scPos.bottom}
    left={scPos.left}
    bind:selected={scSelected}
    onPick={(u) => {
      if (!composerEl) return;
      const caret = composerEl.selectionStart;
      const start = caret - (shortcodeQuery!.length + 1);
      replaceRange(start, caret, u, start + u.length, start + u.length);
      shortcodeQuery = null;
    }}
  />
{/if}

{#if formatBarVisible && popoverPos}
  <div
    class="format-bar-floating"
    role="toolbar"
    tabindex="0"
    aria-label={t('chat.composer.markdownAria')}
    style="top: {popoverPos.top}px; left: {popoverPos.left}px;"
    onmousedown={(e) => e.preventDefault()}
  >
    <button
      class="fmt-btn"
      title="{t('chat.composer.formatBold')}  (⌘B)"
      aria-label={t('chat.composer.formatBold')}
      onmousedown={(e) => e.preventDefault()}
      onclick={() => handleFormatClick('**')}
    >
      <Bold size={14} />
    </button>
    <button
      class="fmt-btn"
      title="{t('chat.composer.formatItalic')}  (⌘I)"
      aria-label={t('chat.composer.formatItalic')}
      onmousedown={(e) => e.preventDefault()}
      onclick={() => handleFormatClick('_')}
    >
      <Italic size={14} />
    </button>
    <button
      class="fmt-btn"
      title="{t('chat.composer.formatStrike')}  (⌘⇧X)"
      aria-label={t('chat.composer.formatStrike')}
      onmousedown={(e) => e.preventDefault()}
      onclick={() => handleFormatClick('~~')}
    >
      <Strikethrough size={14} />
    </button>
    <button
      class="fmt-btn"
      title="{t('chat.composer.formatCode')}  (⌘E)"
      aria-label={t('chat.composer.formatCode')}
      onmousedown={(e) => e.preventDefault()}
      onclick={handleCodeClick}
    >
      <Code size={14} />
    </button>
    <button
      class="fmt-btn"
      title="{t('chat.composer.formatSpoiler')}  (⌘⇧P)"
      aria-label={t('chat.composer.formatSpoiler')}
      onmousedown={(e) => e.preventDefault()}
      onclick={() => handleFormatClick('||')}
    >
      <EyeOff size={14} />
    </button>
    <button
      class="fmt-btn"
      title="{t('chat.composer.formatLink')}  (⌘K)"
      aria-label={t('chat.composer.formatLink')}
      onmousedown={(e) => e.preventDefault()}
      onclick={handleLinkClick}
    >
      <Link size={14} />
    </button>
  </div>
{/if}

<style>
  .composer {
    background: var(--bg-secondary);
    backdrop-filter: blur(20px) saturate(140%);
    -webkit-backdrop-filter: blur(20px) saturate(140%);
    padding: 4px 8px;
    position: relative;
    flex-shrink: 0;
    border-radius: var(--radius-lg);
    border: 1px solid var(--border-light);
    box-shadow:
      0 1px 2px rgba(0, 0, 0, 0.04),
      0 8px 24px rgba(0, 0, 0, 0.08);
    pointer-events: auto;
  }
  /* Translucency only where color-mix() exists: a color-mix() value containing
     var() computes to `transparent` on engines without it (Chrome < 111). */
  @supports (background: color-mix(in srgb, red 50%, transparent)) {
    .composer {
      background: color-mix(in srgb, var(--bg-secondary) 80%, transparent);
    }
  }
  .composer:focus-within {
    border-color: var(--accent-selected);
  }

  .format-bar-floating {
    position: fixed;
    z-index: 1000;
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 3px;
    background: var(--surface);
    backdrop-filter: blur(14px) saturate(140%);
    -webkit-backdrop-filter: blur(14px) saturate(140%);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-md);
    box-shadow: 0 6px 20px rgba(0, 0, 0, 0.18);
    width: fit-content;
    animation: fmt-in 160ms cubic-bezier(0.34, 1.56, 0.64, 1);
  }
  @keyframes fmt-in {
    from {
      opacity: 0;
      transform: translateY(4px) scale(0.94);
    }
    to {
      opacity: 1;
      transform: translateY(0) scale(1);
    }
  }
  .fmt-btn {
    width: 28px;
    height: 28px;
    border-radius: var(--radius-sm);
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    transition: all var(--transition);
  }
  @media (hover: hover) {
    .fmt-btn:hover {
      background: var(--bg-hover);
      color: var(--text-primary);
    }
  }
  .fmt-btn:active {
    transform: scale(0.92);
  }

  .composer-context {
    display: flex;
    align-items: stretch;
    gap: 8px;
    padding: 6px 10px;
    margin-bottom: 6px;
    background: var(--accent-dim);
    border-radius: var(--radius-md);
    font-size: 12.5px;
    animation: slideUp 0.15s ease-out;
  }
  .composer-context.editing {
    background: rgba(251, 191, 36, 0.12);
  }
  .ctx-bar {
    width: 3px;
    background: var(--accent);
    border-radius: 2px;
  }
  .composer-context.editing .ctx-bar {
    background: var(--warning);
  }
  .ctx-body {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 0;
    justify-content: center;
  }
  .ctx-label {
    font-weight: 700;
    color: var(--accent-hover);
    font-size: var(--text-2xs);
    text-transform: uppercase;
    letter-spacing: 0.02em;
  }
  .composer-context.editing .ctx-label {
    color: var(--warning);
  }
  .ctx-preview {
    color: var(--text-muted);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    word-break: break-word;
  }
  .ctx-cancel {
    width: 26px;
    height: 26px;
    align-self: center;
    border-radius: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    transition: all var(--transition);
    flex-shrink: 0;
  }
  @media (hover: hover) {
    .ctx-cancel:hover {
      background: rgba(248, 113, 113, 0.15);
      color: var(--danger);
    }
  }

  @keyframes slideUp {
    from {
      opacity: 0;
      transform: translateY(4px);
    }
    to {
      opacity: 1;
      transform: translateY(0);
    }
  }

  .composer-row {
    display: flex;
    align-items: flex-end;
    gap: 2px;
    padding: 0;
    transition: border-color var(--transition);
  }

  .composer-btn {
    width: 32px;
    height: 32px;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    border-radius: 50%;
    transition: all var(--transition);
    flex-shrink: 0;
  }
  @media (hover: hover) {
    .composer-btn:hover:not(:disabled) {
      color: var(--text-primary);
      background: var(--bg-hover);
    }
  }
  .composer-btn:active:not(:disabled) {
    transform: scale(0.92);
  }
  .composer-btn:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }

  .emoji-compose-anchor {
    position: relative;
  }
  .emoji-compose-layer {
    position: fixed;
    z-index: 250;
    animation: pickerFadeIn 0.12s ease;
  }
  @keyframes pickerFadeIn {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  .input-stack {
    flex: 1;
    position: relative;
    min-width: 0;
  }

  textarea,
  .input-mirror {
    padding: 6px 10px;
    font-size: 14.5px;
    line-height: 1.35;
    font-family: inherit;
    letter-spacing: normal;
    tab-size: 2;
  }
  textarea,
  .mirror-text {
    white-space: pre-wrap;
    overflow-wrap: break-word;
  }
  textarea {
    display: block;
    width: 100%;
    background: transparent;
    border: none;
    color: transparent;
    -webkit-text-fill-color: transparent;
    caret-color: var(--text-primary);
    resize: none;
    min-height: 32px;
    max-height: 160px;
    outline: none;
    position: relative;
  }
  textarea::selection {
    background: color-mix(in srgb, var(--accent) 30%, transparent);
    color: transparent;
    -webkit-text-fill-color: transparent;
  }
  .input-stack.composing textarea {
    color: var(--text-primary);
    -webkit-text-fill-color: var(--text-primary);
  }
  .input-stack.composing .mirror-text {
    visibility: hidden;
  }

  .input-mirror {
    position: absolute;
    top: 0;
    left: 0;
    overflow: hidden;
    pointer-events: none;
    color: var(--text-primary);
    user-select: none;
  }
  .mirror-text {
    position: relative;
  }
  .mirror-code :global(.fence-mark) {
    color: var(--code-muted);
  }
  .code-panel {
    position: absolute;
    left: 2px;
    right: 2px;
    border-radius: var(--radius-md);
    background: var(--code-bg);
    border: 1px solid var(--code-border);
    border-left: 2px solid var(--accent);
    box-shadow: 0 1px 3px rgba(0, 0, 0, 0.12);
  }
  textarea::placeholder {
    color: var(--text-muted);
    -webkit-text-fill-color: var(--text-muted);
  }
  textarea:disabled {
    opacity: 0.5;
  }

  .char-count {
    align-self: center;
    font-size: var(--text-2xs);
    font-variant-numeric: tabular-nums;
    color: var(--text-muted);
    padding: 0 4px;
    flex-shrink: 0;
  }
  .char-count.over {
    color: var(--danger);
    font-weight: 700;
  }

  .send-btn {
    width: 32px;
    height: 32px;
    background: transparent;
    color: var(--text-muted);
    border-radius: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
    transition:
      background 200ms cubic-bezier(0.34, 1.56, 0.64, 1),
      color 200ms ease,
      transform 200ms cubic-bezier(0.34, 1.56, 0.64, 1);
    flex-shrink: 0;
    transform: scale(0.9);
    opacity: 0.7;
  }
  .send-btn.ready {
    background: var(--accent);
    color: #fff;
    transform: scale(1);
    opacity: 1;
  }
  @media (hover: hover) {
    .send-btn.ready:hover {
      background: var(--accent-hover);
      transform: scale(1.06);
    }
  }
  .send-btn:active:not(:disabled) {
    transform: scale(0.92);
  }
  .send-btn:disabled {
    cursor: not-allowed;
  }
  .send-btn :global(svg) {
    transition: transform 200ms cubic-bezier(0.34, 1.56, 0.64, 1);
  }
  .send-btn.ready :global(svg) {
    transform: translateX(1px);
  }

  .blocked-bar {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 14px;
    color: var(--text-muted);
    font-size: var(--text-sm);
  }
  .blocked-link {
    color: var(--accent);
    font-size: var(--text-sm);
    font-weight: 600;
    padding: 0;
  }
  @media (hover: hover) {
    .blocked-link:hover {
      text-decoration: underline;
    }
  }

  @media (max-width: 768px) {
    .composer {
      padding-left: 8px;
      padding-right: 8px;
    }
    textarea,
    .input-mirror {
      font-size: 16px;
    }
  }
</style>
