<script lang="ts">
  import { slide } from 'svelte/transition';
  import { Sparkles, ChevronDown } from '@lucide/svelte';
  import { groupLabel, latestEntry, olderEntries } from '#lib/changelog.js';
  import { readRaw, writeRaw } from '#lib/utils/storage.js';
  import { t } from '#lib/i18n/index.js';

  const WHATS_NEW_KEY = 'kursal_whatsnew_seen';

  const whatsNew = latestEntry();
  const history = olderEntries();

  // Auto-expanded until the user collapses it once for this version.
  let whatsNewOpen = $state(readRaw(WHATS_NEW_KEY) !== whatsNew?.version);
  let historyOpen = $state(false);

  function toggleWhatsNew() {
    whatsNewOpen = !whatsNewOpen;
    if (!whatsNewOpen && whatsNew) {
      writeRaw(WHATS_NEW_KEY, whatsNew.version);
      historyOpen = false;
    }
  }
</script>

{#if whatsNew}
  <section class="whats-new" aria-label={t('home.whatsNew')}>
    <button class="whats-new-header" onclick={toggleWhatsNew} aria-expanded={whatsNewOpen}>
      <span class="whats-new-title">
        <Sparkles size={14} />
        {t('home.whatsNew')}
      </span>
      <span class="version-tag">v{whatsNew.version}</span>
      <span class={['chevron', { up: whatsNewOpen }]}>
        <ChevronDown size={15} />
      </span>
    </button>
    {#if whatsNewOpen}
      <div class="whats-new-body" transition:slide={{ duration: 220 }}>
        <div class="groups">
          {#each whatsNew.groups as group (group.kind)}
            <div class="group" data-kind={group.kind}>
              <span class="group-title">{groupLabel(group.kind)}</span>
              <ul>
                {#each group.items as item}
                  <li>{item}</li>
                {/each}
              </ul>
            </div>
          {/each}
        </div>
        {#if history.length > 0}
          <button
            class="history-toggle"
            onclick={() => (historyOpen = !historyOpen)}
            aria-expanded={historyOpen}
          >
            <span class={['chevron', { up: historyOpen }]}>
              <ChevronDown size={13} />
            </span>
            {t('home.olderVersions')}
          </button>
          {#if historyOpen}
            <div class="history" transition:slide={{ duration: 200 }}>
              {#each history as entry (entry.version)}
                <div class="history-entry">
                  <span class="version-tag">v{entry.version}</span>
                  <div class="groups">
                    {#each entry.groups as group (group.kind)}
                      <div class="group" data-kind={group.kind}>
                        <span class="group-title">{groupLabel(group.kind)}</span>
                        <ul>
                          {#each group.items as item}
                            <li>{item}</li>
                          {/each}
                        </ul>
                      </div>
                    {/each}
                  </div>
                </div>
              {/each}
            </div>
          {/if}
        {/if}
      </div>
    {/if}
  </section>
{/if}

<style>
  .whats-new {
    border: 1px solid var(--border);
    background: var(--bg-tertiary);
    border-radius: var(--radius-md);
    padding: 6px 8px;
    animation: rise 0.4s cubic-bezier(0.22, 1, 0.36, 1) 120ms both;
  }
  @media (prefers-reduced-motion: reduce) {
    .whats-new {
      animation: none;
    }
  }
  .whats-new-body {
    padding-bottom: 6px;
  }
  .whats-new-header {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    padding: 6px;
    border-radius: var(--radius-sm);
    text-align: left;
    transition: background var(--transition);
  }
  @media (hover: hover) {
    .whats-new-header:hover {
      background: var(--bg-hover);
    }
  }
  .chevron {
    margin-left: auto;
    display: inline-flex;
    color: var(--text-muted);
    transition: transform 150ms ease;
  }
  .chevron.up {
    transform: rotate(180deg);
  }
  .whats-new-title {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: var(--text-xs);
    font-weight: 700;
    color: var(--accent);
  }
  .version-tag {
    font-family: var(--font-mono);
    font-size: 10.5px;
    color: var(--text-muted);
    background: var(--bg-input);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-sm);
    padding: 1px 6px;
  }
  .groups {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin-top: 8px;
  }
  .group-title {
    display: block;
    padding-left: 6px;
    font-size: 10.5px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-muted);
  }
  .group[data-kind='features'] .group-title {
    color: var(--accent);
  }
  ul {
    margin: 4px 0 0;
    padding-left: 24px;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  li {
    font-size: 12.5px;
    color: var(--text-secondary);
    line-height: 1.45;
  }
  .history-toggle {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    margin: 10px 0 0 6px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-muted);
    transition: color var(--transition);
  }
  @media (hover: hover) {
    .history-toggle:hover {
      color: var(--text-secondary);
    }
  }
  .history-toggle .chevron {
    margin-left: 0;
  }
  .history {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin-top: 10px;
    padding: 10px 6px 0;
    border-top: 1px solid var(--border-light);
    max-height: 220px;
    overflow-y: auto;
  }
  .history-entry .groups {
    margin-top: 6px;
    gap: 8px;
  }
</style>
