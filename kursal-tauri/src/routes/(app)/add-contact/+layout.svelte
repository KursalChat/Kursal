<script lang="ts">
  import { t } from '#lib/i18n/index.js';
  import PageHeader from '#lib/components/PageHeader.svelte';
  import { navigateUp } from '#lib/state/overlays.svelte.js';
  import { viewport } from '#lib/state/viewport.svelte.js';

  let { children } = $props();
</script>

<div class="add-contact">
  <PageHeader onBack={viewport.compact ? navigateUp : undefined} inset={16}>
    <span class="prompt">~/</span>{t('addContact.methodSelection.heading')}
  </PageHeader>

  <div class="ac-body">
    {@render children()}
  </div>
</div>

<style>
  .add-contact {
    --ac-pad-left: max(16px, var(--safe-left), calc((100% - 760px) / 2));
    --ac-pad-right: max(16px, var(--safe-right), calc((100% - 760px) / 2));
    height: 100%;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }

  .prompt {
    color: var(--accent);
    font-weight: 600;
    font-family: var(--font-mono);
  }

  .ac-body {
    flex: 1;
    overflow-y: auto;
    padding-block: 20px calc(20px + var(--safe-bottom));
    padding-inline: var(--ac-pad-left) var(--ac-pad-right);
  }

  @media (max-width: 768px) {
    .ac-body {
      padding-block: 16px calc(16px + var(--safe-bottom));
      padding-inline: max(12px, var(--safe-left)) max(12px, var(--safe-right));
    }
  }
</style>
