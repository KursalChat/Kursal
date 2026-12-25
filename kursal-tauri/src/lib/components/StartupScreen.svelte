<script lang="ts">
  import { Check, ChevronRight, Copy, RotateCcw, ScrollText, TriangleAlert } from '@lucide/svelte';
  import Button from './Button.svelte';
  import Spinner from './Spinner.svelte';
  import LogViewerModal from './settings/LogViewerModal.svelte';
  import { openLogFolder } from '#lib/api/fs.js';
  import { getStartOverFolder } from '#lib/api/startup.js';
  import { OS, isMobile } from '#lib/api/window.js';
  import { confirmDialog } from '#lib/state/confirm.svelte.js';
  import { startupState } from '#lib/state/startup.svelte.js';
  import { copyText } from '#lib/utils/clipboard.js';
  import { notifyError } from '#lib/utils/errors.js';
  import { flash } from '#lib/utils/flash.svelte.js';
  import { t } from '#lib/i18n/index.js';
  import type { StartupErrorCode } from '#lib/types.js';

  const REASONS: Record<StartupErrorCode, string> = {
    wrong_key: 'startup.wrongKey',
    missing_key: 'startup.missingKey',
    keychain_unavailable: 'startup.keychainUnavailable',
    database_in_use: 'startup.databaseInUse',
    database_damaged: 'startup.databaseDamaged',
    disk_full: 'startup.diskFull',
    no_permission: 'startup.noPermission',
    other: 'startup.other',
  };
  const HINTS: Partial<Record<StartupErrorCode, string>> = {
    wrong_key: 'startup.wrongKeyHint',
    missing_key: OS === 'linux' ? 'startup.missingKeyLinuxHint' : undefined,
  };
  const CAN_START_OVER: StartupErrorCode[] = ['wrong_key', 'missing_key', 'database_damaged'];

  const failure = $derived(startupState.failure);
  const hint = $derived(failure && HINTS[failure.code]);
  const copied = flash();
  let logsOpen = $state(false);
  let headingEl = $state<HTMLElement | null>(null);
  let actionsEl = $state<HTMLElement | null>(null);

  // A retry disables its button, which drops the keyboard focus.
  $effect(() => {
    if (startupState.failedAttempts > 1) actionsEl?.querySelector('button')?.focus();
    else headingEl?.focus();
  });

  async function openLogs() {
    if (isMobile) {
      logsOpen = true;
      return;
    }
    try {
      await openLogFolder();
    } catch (e) {
      notifyError(e);
    }
  }

  async function startOver() {
    try {
      const folder = isMobile ? null : await getStartOverFolder();
      const confirmed = await confirmDialog({
        title: t('startup.startOverTitle'),
        message: t('startup.startOverMessage'),
        points: [
          t('startup.startOverPointData'),
          t('startup.startOverPointIdentity'),
          t('startup.startOverPointKept'),
        ],
        detail: folder ? t('startup.startOverFolder', { path: folder }) : undefined,
        confirmLabel: t('startup.startOverConfirm'),
        tone: 'danger',
        enterConfirms: false,
      });
      if (confirmed) await startupState.startFresh();
    } catch (e) {
      notifyError(e, 'startup.startOverFailed');
    }
  }
</script>

<div class="mac-drag" data-tauri-drag-region aria-hidden="true"></div>
<main class="startup">
  {#if failure}
    <div class="content">
      <span class="icon"><TriangleAlert size={22} /></span>
      <h1 bind:this={headingEl} tabindex="-1" aria-describedby="startup-reason">
        {t('startup.title')}
      </h1>
      <div id="startup-reason">
        <p class="reason">{t(REASONS[failure.code] ?? REASONS.other)}</p>
        {#if hint}
          <p class="hint">{t(hint)}</p>
        {/if}
      </div>

      <p class="still" role="status">
        {startupState.failedAttempts > 1 && !startupState.busy ? t('startup.stillFailing') : ''}
      </p>
      <div class="actions" bind:this={actionsEl}>
        <Button loading={startupState.busy} onclick={() => void startupState.retry()}>
          <RotateCcw size={15} />
          {t('common.tryAgain')}
        </Button>
        <Button variant="secondary" onclick={() => void openLogs()}>
          <ScrollText size={15} />
          {t('startup.openLogs')}
        </Button>
      </div>
      {#if CAN_START_OVER.includes(failure.code)}
        <button
          class="start-over"
          type="button"
          disabled={startupState.busy}
          onclick={() => void startOver()}
        >
          {t('startup.startOver')}
        </button>
      {/if}

      <details>
        <summary>
          <ChevronRight size={14} />
          {t('startup.details')}
        </summary>
        <div class="detail">
          <pre class="selectable">{failure.detail}</pre>
          <button
            class="copy"
            type="button"
            onclick={() => void copyText(failure.detail, { flash: copied })}
          >
            {#if copied.active}
              <Check size={13} />
              <span role="status">{t('common.copied')}</span>
            {:else}
              <Copy size={13} />
              <span>{t('common.copy')}</span>
            {/if}
          </button>
        </div>
      </details>
    </div>
  {:else}
    <div class="starting" role="status">
      <Spinner size={22} />
      <span class="sr-only">{t('startup.starting')}</span>
    </div>
  {/if}
</main>

{#if logsOpen}
  <LogViewerModal onClose={() => (logsOpen = false)} />
{/if}

<style>
  .mac-drag {
    display: none;
  }
  :global(html.mac) .mac-drag {
    display: block;
    position: fixed;
    top: 0;
    left: 0;
    right: 0;
    height: 28px;
    z-index: 1;
  }
  .startup {
    position: absolute;
    inset: 0;
    display: flex;
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: calc(32px + var(--safe-top)) calc(20px + var(--safe-right))
      calc(24px + var(--safe-bottom)) calc(20px + var(--safe-left));
  }
  .content {
    margin: auto;
    width: 100%;
    max-width: 420px;
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
  }
  /* Most starts are over before this shows. */
  .starting {
    margin: auto;
    animation: appear var(--dur-base) var(--ease-out) 400ms both;
  }
  @keyframes appear {
    from {
      opacity: 0;
    }
  }
  .icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 44px;
    height: 44px;
    border-radius: var(--radius-lg);
    background: var(--danger-dim);
    color: var(--danger);
  }
  h1 {
    margin: 16px 0 8px;
    font-size: var(--text-2xl);
    font-weight: 700;
    color: var(--text-primary);
    outline: none;
  }
  .reason,
  .hint {
    margin: 0;
    font-size: 14px;
    line-height: 1.6;
    color: var(--text-secondary);
  }
  .hint {
    margin-top: 6px;
    font-size: var(--text-sm);
    color: var(--text-muted);
  }
  .still {
    margin: 12px 0 8px;
    min-height: 1.5em;
    font-size: var(--text-sm);
    line-height: 1.5;
    color: var(--danger);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 8px;
  }
  .start-over {
    min-height: 44px;
    margin-top: 4px;
    padding: 0 12px;
    border: none;
    background: none;
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-secondary);
    text-decoration: underline;
    text-underline-offset: 3px;
    cursor: pointer;
    transition: color var(--transition);
  }
  .start-over:disabled {
    opacity: 0.5;
    cursor: default;
  }
  @media (hover: hover) {
    .start-over:not(:disabled):hover,
    summary:hover {
      color: var(--text-primary);
    }
  }
  details {
    width: 100%;
    margin-top: 16px;
  }
  summary {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    min-height: 36px;
    padding: 0 8px;
    list-style: none;
    font-size: var(--text-xs);
    color: var(--text-muted);
    cursor: pointer;
    transition: color var(--transition);
  }
  summary::-webkit-details-marker {
    display: none;
  }
  summary :global(svg) {
    transition: transform var(--transition);
  }
  details[open] summary :global(svg) {
    transform: rotate(90deg);
  }
  .detail {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-top: 4px;
    padding: 10px 12px;
    text-align: left;
    background: var(--surface-soft);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-md);
  }
  pre {
    margin: 0;
    font-family: var(--font-mono);
    font-size: var(--text-xs);
    line-height: 1.5;
    color: var(--text-secondary);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .copy {
    align-self: flex-end;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    min-height: 28px;
    padding: 4px 8px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-secondary);
    font-size: var(--text-2xs);
    font-weight: 600;
    color: var(--text-secondary);
    cursor: pointer;
    transition: color var(--transition);
  }
  @media (hover: hover) {
    .copy:hover {
      color: var(--text-primary);
    }
  }
</style>
