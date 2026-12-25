<script lang="ts">
  import { t } from '#lib/i18n/index.js';
  import { formatBytes } from '#lib/utils/bytes.js';
  import { etaMs, isStalled, type TransferRate } from '#lib/utils/transferRate.js';

  let { rate }: { rate: TransferRate } = $props();

  let now = $state(Date.now());
  $effect(() => {
    const iv = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(iv);
  });

  const stalled = $derived(isStalled(rate, now));
  const eta = $derived(etaMs(rate, now) ?? 0);
  const minutes = $derived(Math.round(eta / 60_000));
  const speed = $derived(formatBytes(rate.bytesPerMs * 1000));
</script>

{#if stalled}
  {t('chat.bubble.transferWaiting')}
{:else}
  {#if eta < 60_000}
    {t('chat.bubble.transferEtaUnderMinute')}
  {:else if minutes <= 90}
    {t('chat.bubble.transferEtaMinutes', { n: minutes })}
  {:else}
    {t('chat.bubble.transferEtaHours', { n: Math.round(minutes / 60) })}
  {/if}
  · {t('chat.bubble.transferSpeed', { speed })}
{/if}
