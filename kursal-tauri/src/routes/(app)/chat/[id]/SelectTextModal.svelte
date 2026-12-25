<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { X, Code, Type } from '@lucide/svelte';
  import { t } from '#lib/i18n/index.js';
  import Sheet from '#lib/components/Sheet.svelte';
  import { renderMarkdown } from './chat-utils';

  interface Props {
    text: string;
    onClose: () => void;
  }

  let { text, onClose }: Props = $props();
  let textEl: HTMLDivElement | null = $state(null);
  let showRaw = $state(false);

  function selectAll() {
    void tick().then(() => {
      if (!textEl) return;
      const range = document.createRange();
      range.selectNodeContents(textEl);
      const sel = window.getSelection();
      sel?.removeAllRanges();
      sel?.addRange(range);
    });
  }

  function toggleRaw() {
    showRaw = !showRaw;
    selectAll();
  }

  onMount(selectAll);
</script>

<!-- A centred dialog even on phones: dragging a sheet would fight the text selection. -->
<Sheet
  mode="dialog"
  title={t('chat.selectText.dialogAriaLabel')}
  {onClose}
  width={520}
  maxHeight="min(70vh, 560px, 100%)"
  padding="14px"
  gap="0"
  z={320}
>
  <div class="select-head">
    <span class="select-title">{t('chat.selectText.title')}</span>
    <div class="select-actions">
      <button
        class="select-mode"
        onclick={toggleRaw}
        title={showRaw ? t('chat.selectText.viewFormatted') : t('chat.selectText.viewMarkdown')}
        aria-label={
          showRaw ? t('chat.selectText.viewFormatted') : t('chat.selectText.viewMarkdown')
        }
      >
        {#if showRaw}
          <Type size={15} /><span>{t('chat.selectText.viewFormatted')}</span>
        {:else}
          <Code size={15} /><span>{t('chat.selectText.viewMarkdown')}</span>
        {/if}
      </button>
      <button class="select-close" onclick={onClose} aria-label={t('chat.selectText.close')}>
        <X size={18} />
      </button>
    </div>
  </div>
  <div class="select-hint">{t('chat.selectText.hint')}</div>
  <div
    class={['select-body', { raw: showRaw }]}
    dir="auto"
    bind:this={textEl}
    role="textbox"
    aria-readonly="true"
    tabindex="-1"
  >
    {#if showRaw}
      {text}
    {:else}
      {@html renderMarkdown(text, false, false)}
    {/if}
  </div>
  <button class="select-all-btn" onclick={selectAll}>{t('chat.selectText.selectAll')}</button>
</Sheet>

<style>
  .select-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 4px;
  }
  .select-title {
    font-size: var(--text-md);
    font-weight: 600;
    color: var(--text-primary);
  }
  .select-actions {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .select-mode {
    display: flex;
    align-items: center;
    gap: 5px;
    height: 30px;
    padding: 0 10px;
    border-radius: var(--radius-md);
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-secondary);
    background: var(--bg-hover);
  }
  .select-mode:active {
    transform: scale(0.96);
  }
  .select-close {
    width: 32px;
    height: 32px;
    border-radius: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
  }
  .select-close:active {
    background: var(--bg-hover);
  }

  .select-all-btn {
    margin-top: 10px;
    align-self: flex-end;
    height: 32px;
    padding: 0 14px;
    border-radius: var(--radius-md);
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--on-accent);
    background: var(--accent-solid);
  }
  .select-all-btn:active {
    transform: scale(0.97);
  }

  .select-hint {
    font-size: var(--text-xs);
    color: var(--text-muted);
    margin-bottom: 8px;
  }

  .select-body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    padding: 12px;
    color: var(--text-primary);
    font-size: var(--text-md);
    line-height: 1.5;
    word-break: break-word;
    user-select: text;
    -webkit-user-select: text;
    -webkit-touch-callout: default;
    outline: none;
  }

  .select-body.raw {
    white-space: pre-wrap;
    font-family: var(--font-mono);
    font-size: 13.5px;
  }
  .select-body :global(p) {
    margin: 0;
  }
  .select-body :global(p + p) {
    margin-top: 0.5em;
  }
  .select-body :global(code) {
    font-family: var(--font-mono);
    font-size: 0.88em;
  }
  /* Nothing listens for clicks in here, so the copy button would be inert. */
  .select-body :global(.md-code-bar) {
    display: none;
  }
  .select-body :global(pre code) {
    font-size: 1em;
  }
  .select-body :global(ul),
  .select-body :global(ol) {
    margin: 0.4em 0;
    padding-left: 1.3em;
  }
  .select-body :global(.spoiler) {
    filter: none;
  }
</style>
