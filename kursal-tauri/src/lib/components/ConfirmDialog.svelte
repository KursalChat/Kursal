<script lang="ts">
  import { AlertTriangle, Check, Copy, ExternalLink, Info, ShieldAlert } from '@lucide/svelte';
  import { confirmState } from '#lib/state/confirm.svelte.js';
  import { copyText } from '#lib/utils/clipboard.js';
  import { flash } from '#lib/utils/flash.svelte.js';
  import { t } from '#lib/i18n/index.js';
  import Button from './Button.svelte';
  import Sheet from './Sheet.svelte';
  import Checkbox from './settings/Checkbox.svelte';

  let holdProgress = $state(1); // 0..1, starts at 0 if holdMs set, else 1 (unlocked)
  let holdRaf = 0;
  const copied = flash();

  async function copyCode(text: string) {
    await copyText(text, { flash: copied });
  }

  const holdMs = $derived(confirmState.options?.holdMs ?? 0);
  const locked = $derived(holdMs > 0 && holdProgress < 1);
  const dismissible = $derived(confirmState.options?.dismissible ?? true);

  function onKey(e: KeyboardEvent) {
    if (!confirmState.open || e.key !== 'Enter') return;
    const focused = document.activeElement;
    const inDialog = !!focused?.closest('[aria-labelledby="confirm-title"]');
    // A focused button answers Enter itself. A held key, or one typed elsewhere as
    // the dialog opened, was never meant as an answer.
    if (inDialog && !e.repeat && focused?.matches('button')) return;
    e.preventDefault();
    const enterConfirms = confirmState.options?.enterConfirms ?? true;
    if (inDialog && !e.repeat && !locked && enterConfirms) confirmState.confirm();
  }

  $effect(() => {
    if (!confirmState.open) return;
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });

  $effect(() => {
    if (!confirmState.open) {
      cancelAnimationFrame(holdRaf);
      holdProgress = 1;
      return;
    }
    if (holdMs <= 0) {
      holdProgress = 1;
      return;
    }
    holdProgress = 0;
    const start = performance.now();
    const tick = (now: number) => {
      const p = Math.min(1, (now - start) / holdMs);
      holdProgress = p;
      if (p < 1) holdRaf = requestAnimationFrame(tick);
    };
    holdRaf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(holdRaf);
  });
</script>

{#if confirmState.open && confirmState.options}
  {const o = $derived(confirmState.options)}
  {const tone = $derived(o.tone ?? 'default')}
  <Sheet
    labelledBy="confirm-title"
    onClose={() => confirmState.cancel()}
    {dismissible}
    width={o.code ? 560 : 420}
    padding="0"
    gap="0"
  >
    <div class="head" data-tone={tone}>
      <div class="icon-wrap" data-tone={tone}>
        {#if tone === 'danger'}
          <ShieldAlert size={18} />
        {:else if tone === 'warning'}
          <AlertTriangle size={18} />
        {:else}
          <Info size={18} />
        {/if}
      </div>
      <h3 id="confirm-title">{o.title}</h3>
    </div>
    <div class="body">
      {#if o.message}
        <p class="message">{o.message}</p>
      {/if}
      {#if o.points?.length}
        <ul class="points">
          {#each o.points as point (point)}
            <li>{point}</li>
          {/each}
        </ul>
      {/if}
      {#if o.detail}
        <p class="detail">{o.detail}</p>
      {/if}
      {#if o.sections?.length}
        <div class="sections">
          {#each o.sections as s (s.title)}
            <div class="section">
              <span class="section-title">{s.title}</span>
              <ul>
                {#each s.items as item}
                  <li>{item}</li>
                {/each}
              </ul>
            </div>
          {/each}
        </div>
      {/if}
      {#if o.code}
        <div class="code-wrap">
          <pre class="code">{o.code}</pre>
          <button class="copy" type="button" onclick={() => copyCode(o.code ?? '')}>
            {#if copied.active}
              <Check size={13} />
              <span>{t('common.copied')}</span>
            {:else}
              <Copy size={13} />
              <span>{t('common.copy')}</span>
            {/if}
          </button>
        </div>
      {/if}
      {#if o.link}
        <button class="body-link" type="button" onclick={o.link.onClick}>
          {o.link.label}
          <ExternalLink size={12} />
        </button>
      {/if}
      {#if o.checkbox}
        <label class="check-row">
          <Checkbox
            checked={confirmState.checkboxChecked}
            onchange={(v) => confirmState.setChecked(v)}
          />
          <span>{o.checkbox.label}</span>
        </label>
      {/if}
    </div>
    <div class="foot">
      {#if !o.hideCancel}
        <Button variant="secondary" onclick={() => confirmState.cancel()}>
          {o.cancelLabel ?? t('common.cancel')}
        </Button>
      {/if}
      <div class={['foot-actions', { 'has-preferred': o.preferredAction }]}>
        {#if o.preferredAction}
          <Button variant="primary" onclick={o.preferredAction.onClick}>
            {o.preferredAction.label}
            <ExternalLink size={13} />
          </Button>
        {/if}
        {#if holdMs > 0}
          <button
            class="hold-btn"
            data-tone={tone}
            disabled={locked}
            onclick={() => confirmState.confirm()}
            aria-busy={locked}
          >
            <span
              class="hold-fill"
              style="transform: scaleX({holdProgress});"
              aria-hidden="true"
            ></span>
            <span class="hold-label">{o.confirmLabel ?? t('common.confirm')}</span>
          </button>
        {:else}
          <Button
            variant={o.preferredAction ? 'secondary' : tone === 'danger' ? 'danger' : 'primary'}
            onclick={() => confirmState.confirm()}
          >
            {o.confirmLabel ?? t('common.confirm')}
          </Button>
        {/if}
      </div>
    </div>
  </Sheet>
{/if}

<style>
  .head {
    display: flex;
    align-items: flex-start;
    gap: 12px;
    padding: 18px 20px 14px;
    flex-shrink: 0;
  }
  .foot > :first-child {
    align-self: flex-start;
  }
  .head h3 {
    margin: 0;
    font-size: 16px;
    font-weight: 700;
    color: var(--text-primary);
  }
  .icon-wrap {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 34px;
    height: 34px;
    border-radius: var(--radius-md);
    flex-shrink: 0;
  }
  .icon-wrap[data-tone='default'] {
    background: var(--accent-dim);
    color: var(--accent);
  }
  .icon-wrap[data-tone='warning'] {
    background: rgba(251, 191, 36, 0.15);
    color: var(--warning);
  }
  .icon-wrap[data-tone='danger'] {
    background: var(--danger-dim);
    color: var(--danger);
  }
  .body {
    padding: 0 20px 18px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-height: 0;
    overflow-y: auto;
  }
  .message {
    margin: 0;
    font-size: 14px;
    color: var(--text-primary);
    line-height: 1.55;
  }
  .detail {
    margin: 0;
    font-size: var(--text-sm);
    color: var(--text-secondary);
    line-height: 1.55;
    overflow-wrap: anywhere;
    max-height: 7.75em;
    overflow-y: auto;
  }
  .points {
    margin: 0;
    padding-left: 18px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: var(--text-sm);
    color: var(--text-secondary);
    line-height: 1.55;
  }
  .sections {
    display: flex;
    flex-direction: column;
    gap: 14px;
    margin-top: 4px;
    padding: 12px 14px;
    max-height: 260px;
    overflow-y: auto;
    background: var(--surface-soft);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-md);
  }
  .section-title {
    display: block;
    font-size: var(--text-2xs);
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--accent);
  }
  .sections ul {
    margin: 6px 0 0;
    padding-left: 18px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .sections li {
    font-size: var(--text-sm);
    line-height: 1.5;
    color: var(--text-secondary);
  }
  .code-wrap {
    position: relative;
    margin-top: 4px;
  }
  .code {
    margin: 0;
    max-height: 240px;
    overflow: auto;
    padding: 10px 12px;
    background: var(--surface-soft);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-md);
    font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
    font-size: 11.5px;
    line-height: 1.5;
    color: var(--text-secondary);
    white-space: pre-wrap;
    word-break: break-word;
    user-select: text;
  }
  .copy {
    position: absolute;
    top: 6px;
    right: 6px;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 4px 8px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border);
    background: var(--bg-secondary);
    color: var(--text-secondary);
    font-size: var(--text-2xs);
    font-weight: 600;
    cursor: pointer;
    transition: color var(--transition);
  }
  @media (hover: hover) {
    .copy:hover {
      color: var(--text-primary);
    }
  }
  .body-link {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    align-self: flex-start;
    padding: 0;
    background: none;
    border: none;
    font-size: var(--text-sm);
    color: var(--accent);
    cursor: pointer;
    text-decoration: underline;
    text-underline-offset: 2px;
    transition: color var(--transition);
  }
  @media (hover: hover) {
    .body-link:hover {
      color: var(--text-primary);
    }
  }

  .check-row {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 4px;
    font-size: var(--text-sm);
    color: var(--text-secondary);
    cursor: pointer;
    user-select: none;
  }
  .check-row span {
    overflow-wrap: anywhere;
  }
  .foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 14px 20px 18px;
    border-top: 1px solid var(--border-light);
    background: var(--surface-soft);
    flex-shrink: 0;
  }
  .foot-actions {
    display: flex;
    gap: 8px;
  }
  .foot-actions.has-preferred {
    flex-direction: column;
    align-items: stretch;
  }

  .hold-btn {
    position: relative;
    overflow: hidden;
    min-height: 36px;
    padding: 8px 14px;
    border-radius: var(--radius-md);
    font-size: var(--text-sm);
    font-weight: 600;
    border: 1px solid transparent;
    background: var(--accent-solid);
    color: var(--on-accent);
    cursor: pointer;
    isolation: isolate;
    transition: opacity var(--transition);
  }
  .hold-btn[data-tone='danger'] {
    background: var(--danger);
    border-color: var(--danger);
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.15);
  }
  .hold-btn:disabled {
    cursor: not-allowed;
    opacity: 0.85;
  }
  @media (hover: hover) {
    .hold-btn:not(:disabled):hover {
      background: var(--accent-solid-hover);
    }
    .hold-btn[data-tone='danger']:not(:disabled):hover {
      background: var(--danger-hover);
    }
  }
  .hold-fill {
    position: absolute;
    inset: 0;
    background: rgba(255, 255, 255, 0.22);
    transform-origin: left center;
    transform: scaleX(0);
    z-index: 0;
    pointer-events: none;
  }
  .hold-label {
    position: relative;
    z-index: 1;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-variant-numeric: tabular-nums;
  }
</style>
