<script lang="ts">
  import { Phone, Search, Radio } from '@lucide/svelte';
  import { t } from '#lib/i18n/index.js';

  interface Props {
    callDisabled: boolean;
    onCall: () => void;
    onSearch: () => void;
    onConnection: () => void;
  }

  let { callDisabled, onCall, onSearch, onConnection }: Props = $props();
</script>

<div class="quick">
  <button class="tile" onclick={onCall} disabled={callDisabled}>
    <Phone size={18} />
    <span>{t('profile.quick.call')}</span>
  </button>
  <button class="tile" onclick={onSearch}>
    <Search size={18} />
    <span>{t('profile.quick.search')}</span>
  </button>
  <button class="tile" onclick={onConnection}>
    <Radio size={18} />
    <span>{t('profile.quick.connection')}</span>
  </button>
</div>

<style>
  .quick {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 8px;
    width: 100%;
    margin-top: 4px;
  }
  .tile {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    padding: 12px 4px 10px;
    border-radius: var(--radius-lg);
    background: var(--bg-tertiary);
    color: var(--accent);
    font-size: var(--text-xs);
    font-weight: 600;
    transition:
      background var(--transition),
      scale var(--dur-fast) var(--ease-out);
  }
  .tile span {
    color: var(--text-secondary);
  }
  @media (hover: hover) {
    .tile:hover:not(:disabled) {
      background: var(--bg-hover);
    }
  }
  .tile:active:not(:disabled) {
    scale: 0.96;
  }
  .tile:disabled {
    opacity: 0.5;
  }
</style>
