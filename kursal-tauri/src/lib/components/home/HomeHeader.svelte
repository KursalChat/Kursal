<script lang="ts">
  import { slide } from 'svelte/transition';
  import { ChevronDown } from '@lucide/svelte';
  import HomeHero from './HomeHero.svelte';
  import NodeTiles from './NodeTiles.svelte';
  import WhatsNew from './WhatsNew.svelte';
  import { readFlag, writeFlag } from '#lib/utils/storage.js';
  import { DUR, easeOut } from '#lib/utils/motion.js';
  import { t } from '#lib/i18n/index.js';

  const OPEN_KEY = 'kursal_home_header_open';

  let open = $state(readFlag(OPEN_KEY));

  function toggle() {
    open = !open;
    writeFlag(OPEN_KEY, open);
  }
</script>

<section class="home-header">
  <button
    class="hh-toggle"
    onclick={toggle}
    aria-expanded={open}
    aria-label={open ? t('home.hideDetails') : t('home.showDetails')}
  >
    <span class={['chevron', { up: open }]}><ChevronDown size={16} /></span>
  </button>
  <HomeHero small />
  {#if open}
    <div class="hh-body" transition:slide={{ duration: DUR.base, easing: easeOut }}>
      <NodeTiles />
      <WhatsNew />
    </div>
  {/if}
</section>

<style>
  .home-header {
    position: relative;
    margin: 4px 2px 10px;
    padding: 12px 12px 12px 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg, 14px);
    background: color-mix(in srgb, var(--accent) 4%, var(--bg-tertiary));
  }
  .hh-toggle {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: flex-start;
    justify-content: flex-end;
    padding: 22px 14px 0 0;
    border-radius: inherit;
    color: var(--text-muted);
  }
  .home-header :global(.hero) {
    position: relative;
    pointer-events: none;
    padding-right: 28px;
  }
  .chevron {
    display: inline-flex;
    transition: transform var(--dur-base) var(--ease-out);
  }
  .chevron.up {
    transform: rotate(180deg);
  }
  .hh-body {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding-top: 14px;
  }
</style>
