<script lang="ts">
  import { tick } from 'svelte';
  import { Send, X, Paperclip, Smile } from '@lucide/svelte';
  import { t } from '#lib/i18n/index.js';
  import Spinner from '#lib/components/Spinner.svelte';
  import EmojiPicker from '#lib/components/EmojiPicker.svelte';
  import ShortcodeAutocomplete from './ShortcodeAutocomplete.svelte';
  import FormatBar from './FormatBar.svelte';
  import { computeIndent, openFenceAt } from '#lib/utils/markdown-edit.js';
  import { isImeKey } from '#lib/utils/ime.js';
  import { viewport } from '#lib/state/viewport.svelte.js';
  import { onKeyboardOverlap } from '#lib/utils/viewport.js';
  import { getChatContext } from './chatContext.svelte';
  import { MAX_MESSAGE_LENGTH } from './chat-utils';
  import { ComposerFormat } from './composerFormat.svelte';
  import { Shortcodes } from './composerShortcodes.svelte';
  import { FenceMirror } from './composerMirror.svelte';
  import type { ContactResponse } from '#lib/types.js';

  let { contact }: { contact: ContactResponse } = $props();

  const { data, composer, files, ui } = getChatContext();

  const field = () => composer.el;
  let composerRootEl = $state<HTMLDivElement | null>(null);
  const format = new ComposerFormat(field, () => composerRootEl);
  const shortcodes = new Shortcodes(field, format.replaceRange);
  const mirror = new FenceMirror(() => composer.inputText, field);

  const replyActive = $derived(!!composer.replyingToId);
  const editActive = $derived(!!composer.editingId);
  const nearLimit = $derived(composer.inputText.length > MAX_MESSAGE_LENGTH - 500);
  let composing = $state(false);

  let showEmoji = $state(false);
  let emojiBtnEl = $state<HTMLButtonElement | null>(null);
  let emojiBtnRect = $state<DOMRect | null>(null);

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
    if (viewport.touch) composer.el?.blur();
  }

  // The keyboard moves the composer, so the open picker follows its button.
  $effect(() => {
    if (!showEmoji) return;
    const vv = window.visualViewport;
    const reanchor = () => {
      if (emojiBtnEl) emojiBtnRect = emojiBtnEl.getBoundingClientRect();
    };
    vv?.addEventListener('resize', reanchor);
    vv?.addEventListener('scroll', reanchor);
    const offKeyboard = onKeyboardOverlap(reanchor);
    return () => {
      vv?.removeEventListener('resize', reanchor);
      vv?.removeEventListener('scroll', reanchor);
      offKeyboard();
    };
  });

  function handleEmojiSelect(emoji: string, keepOpen: boolean) {
    const el = composer.el;
    const text = composer.inputText;
    const start = el?.selectionStart ?? text.length;
    const end = el?.selectionEnd ?? text.length;
    const caret = start + emoji.length;
    composer.inputText = text.slice(0, start) + emoji + text.slice(end);
    if (!keepOpen) showEmoji = false;
    // Writing the value sends the caret to the end.
    void tick().then(() => {
      el?.setSelectionRange(caret, caret);
      if (!keepOpen) el?.focus();
    });
  }

  function handlePaste(e: ClipboardEvent) {
    const clip = e.clipboardData;
    if (!clip) return;
    const text = clip.getData('text/plain');
    // Spreadsheets copy their cells as text and as a picture of them.
    const isTable = !!text && /<table[\s>]/i.test(clip.getData('text/html'));
    const image = isTable ? null : [...clip.items].find((it) => it.type.startsWith('image/'));
    if (image) {
      e.preventDefault();
      const blob = image.getAsFile();
      if (blob) void files.pasteImage(blob, image.type.split('/')[1] || 'png');
      return;
    }

    if (!text) return;
    const el = composer.el;
    const selLen = el ? el.selectionEnd - el.selectionStart : 0;
    if (composer.inputText.length - selLen + text.length <= MAX_MESSAGE_LENGTH) return;
    e.preventDefault();
    void files.offerTextAsFile(text);
  }

  const FORMAT_KEYS: Record<string, () => void> = {
    b: () => format.wrap('**'),
    i: () => format.wrap('_'),
    e: format.code,
  };
  const FORMAT_SHIFT_KEYS: Record<string, () => void> = {
    x: () => format.wrap('~~'),
    p: () => format.wrap('||'),
    k: format.link,
  };

  function handleKeydown(e: KeyboardEvent) {
    if (isImeKey(e)) return;
    if (shortcodes.onKeydown(e)) return;
    const el = composer.el;

    if (e.key === 'Tab' && el && !e.metaKey && !e.ctrlKey && !e.altKey) {
      if (openFenceAt(el.value, el.selectionStart)) {
        e.preventDefault();
        format.runEdit(computeIndent(el.value, el.selectionStart, el.selectionEnd, e.shiftKey));
        return;
      }
    }

    if (
      e.key === 'ArrowUp' &&
      composer.inputText === '' &&
      !shortcodes.open &&
      !editActive &&
      !replyActive
    ) {
      e.preventDefault();
      composer.editLast();
      return;
    }

    if (e.key === 'Escape') {
      if (format.visible) {
        e.preventDefault();
        format.hide();
        return;
      }
      if (replyActive) {
        e.preventDefault();
        composer.cancelReply();
        return;
      }
      if (editActive) {
        e.preventDefault();
        composer.cancelEdit();
        return;
      }
    }

    if ((e.metaKey || e.ctrlKey) && !e.altKey) {
      const run = (e.shiftKey ? FORMAT_SHIFT_KEYS : FORMAT_KEYS)[e.key.toLowerCase()];
      if (run) {
        e.preventDefault();
        run();
        return;
      }
    }

    if (e.key === 'Enter' && !e.shiftKey && !viewport.touch && !shortcodes.open) {
      // Inside a block Enter is a newline; ⌘/Ctrl+Enter is the way out.
      if (el && !e.metaKey && !e.ctrlKey && openFenceAt(el.value, el.selectionStart)) return;
      e.preventDefault();
      void composer.send();
    }
  }

  function handleSendClick() {
    void composer.send();
    composer.el?.focus();
  }

  function handleInput() {
    composer.onInput();
    if (format.applying) return;
    format.onInput();
    shortcodes.onInput();
  }
</script>

<div class="composer" bind:this={composerRootEl}>
  {#if contact.blocked}
    <div class="blocked-bar">
      <span>{t('chat.composer.blocked')}</span>
      <button class="blocked-link" onclick={() => ui.openModal('profile')}>
        {t('chat.composer.manage')}
      </button>
    </div>
  {:else if data.terminated}
    <div class="blocked-bar">
      <span>{t('chat.composer.terminated', { name: contact.displayName })}</span>
      <button class="blocked-link" onclick={() => ui.openModal('profile')}>
        {t('chat.composer.manage')}
      </button>
    </div>
  {:else}
    {#if replyActive || editActive}
      <div class={['composer-context', { editing: !replyActive }]}>
        <span class="ctx-bar"></span>
        <div class="ctx-body">
          <span class="ctx-label">
            {replyActive ? t('chat.composer.contextReplying') : t('chat.composer.contextEditing')}
          </span>
          <span class="ctx-preview" dir="auto">
            {replyActive ? composer.replyingPreview : composer.editingPreview}
          </span>
        </div>
        <button
          class="ctx-cancel"
          onclick={replyActive ? composer.cancelReply : composer.cancelEdit}
          aria-label={
            replyActive
              ? t('chat.composer.cancelReplyAriaLabel')
              : t('chat.composer.cancelEditAriaLabel')
          }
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
        onclick={files.openAttach}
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
        >
          <Smile size={18} />
        </button>
      </div>

      <div class={['input-stack', { composing }]}>
        <div class="input-mirror" bind:this={mirror.el} dir="auto" aria-hidden="true">
          {#each mirror.codeBlocks as block, i (i)}
            <div class="code-panel" style="top: {block.top}px; height: {block.height}px"></div>
          {/each}
          <span class="mirror-text">
            {#each mirror.segments as segment, i (i)}
              {#if segment.code}
                <span class="mirror-code">
                  {@html segment.content}
                </span>
              {:else}
                {segment.content}
              {/if}
            {/each}
          </span>
        </div>
        <textarea
          bind:this={composer.el}
          bind:value={composer.inputText}
          dir="auto"
          oninput={handleInput}
          onkeydown={handleKeydown}
          oncontextmenu={format.onContextMenu}
          onmousedown={format.onMouseDown}
          onselect={format.onSelect}
          onscroll={mirror.sync}
          onfocus={format.onFocus}
          onblur={format.onBlur}
          onpaste={handlePaste}
          oncompositionstart={() => (composing = true)}
          oncompositionend={() => (composing = false)}
          placeholder={
            editActive
              ? t('chat.composer.placeholderEditing')
              : replyActive
                ? t('chat.composer.placeholderReplying')
                : t('chat.composer.placeholder', { name: contact.displayName })
          }
          rows="1"
        ></textarea>
      </div>

      {#if nearLimit}
        <span class={['char-count', { over: composer.inputText.length > MAX_MESSAGE_LENGTH }]}>
          {MAX_MESSAGE_LENGTH - composer.inputText.length}
        </span>
      {/if}

      <button
        class={['send-btn', { ready: composer.inputText.trim() && !composer.savingEdit }]}
        onmousedown={(e) => e.preventDefault()}
        onclick={handleSendClick}
        disabled={!composer.inputText.trim() || composer.savingEdit}
        aria-label={t('chat.composer.sendAriaLabel')}
      >
        {#if composer.savingEdit}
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
    style={
      emojiPickerPos
        ? emojiLayerStyle(emojiPickerPos)
        : `bottom:calc(84px + var(--safe-bottom));left:calc(8px + var(--safe-left));`
    }
  >
    <EmojiPicker
      onSelect={handleEmojiSelect}
      onClose={() => (showEmoji = false)}
      autoFocus={!viewport.touch}
    />
  </div>
{/if}

{#if shortcodes.open && shortcodes.pos}
  <ShortcodeAutocomplete
    items={shortcodes.items}
    bottom={shortcodes.pos.bottom}
    left={shortcodes.pos.left}
    bind:selected={shortcodes.selected}
    onPick={shortcodes.pick}
  />
{/if}

{#if format.visible && format.pos}
  <FormatBar {format} top={format.pos.top} left={format.pos.left} />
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
    margin-right: 6px;
  }

  textarea,
  .input-mirror {
    padding: 6px 10px;
    font-size: 14.5px;
    line-height: 1.35;
    font-family: inherit;
    letter-spacing: normal;
    tab-size: 2;
    unicode-bidi: plaintext;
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
    background: var(--accent-solid);
    color: var(--on-accent);
    transform: scale(1);
    opacity: 1;
  }
  @media (hover: hover) {
    .send-btn.ready:hover {
      background: var(--accent-solid-hover);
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
