<script lang="ts">
  import { t } from '#lib/i18n/index.js';
  import { OS } from '#lib/api/window.js';
  import Sheet from './Sheet.svelte';
  import SheetHeader from './SheetHeader.svelte';

  let { open = $bindable(false), onClose }: { open?: boolean; onClose: () => void } = $props();

  const isMac = OS === 'macos';
  const MOD = isMac ? '⌘' : 'Ctrl';
  const ALT = isMac ? '⌥' : 'Alt';
  const SHIFT = isMac ? '⇧' : 'Shift';

  const sections = $derived([
    {
      title: t('shortcuts.secNavigation'),
      rows: [
        { keys: [MOD, 'K'], label: t('shortcuts.openPalette') },
        { keys: [ALT, '↓'], label: t('shortcuts.nextConversation') },
        { keys: [ALT, '↑'], label: t('shortcuts.prevConversation') },
        { keys: [ALT, SHIFT, '↓'], label: t('shortcuts.nextUnread') },
        { keys: [ALT, SHIFT, '↑'], label: t('shortcuts.prevUnread') },
        { keys: [ALT, '1–9'], label: t('shortcuts.jumpToConversation') },
        { keys: [MOD, '/'], label: t('shortcuts.showHelp') },
      ],
    },
    {
      title: t('shortcuts.secConversation'),
      rows: [
        { keys: [MOD, 'F'], label: t('shortcuts.findInChat') },
        { keys: ['End'], label: t('shortcuts.jumpLatest') },
        { keys: ['PageUp', 'PageDown'], label: t('shortcuts.scroll') },
        { keys: ['A–Z'], label: t('shortcuts.focusComposer') },
      ],
    },
    {
      title: t('shortcuts.secComposer'),
      rows: [
        { keys: ['Enter'], label: t('shortcuts.send') },
        { keys: [SHIFT, 'Enter'], label: t('shortcuts.newline') },
        { keys: ['↑'], label: t('shortcuts.editLast') },
        { keys: [MOD, 'B'], label: t('shortcuts.bold') },
        { keys: [MOD, 'I'], label: t('shortcuts.italic') },
        { keys: [MOD, 'E'], label: t('shortcuts.code') },
        { keys: [MOD, SHIFT, 'K'], label: t('shortcuts.link') },
        { keys: [MOD, SHIFT, 'X'], label: t('shortcuts.strike') },
        { keys: [MOD, SHIFT, 'P'], label: t('shortcuts.spoiler') },
      ],
    },
  ]);
</script>

{#if open}
  <Sheet
    title={t('shortcuts.title')}
    {onClose}
    width={540}
    maxHeight="min(80vh, 100%)"
    padding="0"
    gap="0"
    z={2000}
  >
    <SheetHeader title={t('shortcuts.title')} divider {onClose} />
    <div class="sh-body">
      {#each sections as sec (sec.title)}
        <div class="sh-sec">
          <h4>{sec.title}</h4>
          {#each sec.rows as r (r.label)}
            <div class="sh-row">
              <span class="sh-desc">{r.label}</span>
              <span class="sh-keys">
                {#each r.keys as k}
                  <kbd>{k}</kbd>
                {/each}
              </span>
            </div>
          {/each}
        </div>
      {/each}
    </div>
  </Sheet>
{/if}

<style>
  .sh-body {
    overflow-y: auto;
    padding: 8px 18px 18px;
  }
  .sh-sec {
    margin-top: 14px;
  }
  .sh-sec h4 {
    margin: 0 0 6px;
    font-size: var(--text-2xs);
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-muted);
  }
  .sh-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 7px 0;
    border-bottom: 1px solid var(--border-light);
  }
  .sh-row:last-child {
    border-bottom: none;
  }
  .sh-desc {
    font-size: var(--text-sm);
    color: var(--text-secondary);
    min-width: 0;
  }
  .sh-keys {
    display: inline-flex;
    gap: 4px;
    flex-shrink: 0;
  }
  kbd {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 22px;
    height: 22px;
    padding: 0 6px;
    border-radius: var(--radius-sm);
    background: var(--bg-input);
    border: 1px solid var(--border);
    box-shadow: 0 1px 0 var(--border);
    font-family: var(--font-mono);
    font-size: var(--text-2xs);
    font-weight: 600;
    color: var(--text-primary);
  }
</style>
