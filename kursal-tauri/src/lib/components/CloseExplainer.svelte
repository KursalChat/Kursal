<script lang="ts">
  import { t } from '#lib/i18n/index.js';
  import WinstonDialog from './WinstonDialog.svelte';

  // Shown once ever, on the first window close that would silently leave Kursal
  // running in the tray. Stays open until the user picks Keep or Quit.
  let {
    open,
    onKeep,
    onOptOut,
    onCancel,
  }: {
    open: boolean;
    onKeep: () => void;
    onOptOut: () => void;
    onCancel: () => void;
  } = $props();
</script>

{#if open}
  <WinstonDialog
    title={t('layout.closeExplainer.title')}
    skipLabel={t('layout.closeExplainer.optOut')}
    onSkip={onOptOut}
    ctaLabel={t('layout.closeExplainer.confirm')}
    onCta={onKeep}
    onClose={onCancel}
    focusCta
    footer={t('layout.closeExplainer.footer')}
  >
    {t('layout.closeExplainer.body')}
  </WinstonDialog>
{/if}
