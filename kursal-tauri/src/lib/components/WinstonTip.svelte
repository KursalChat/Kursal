<script lang="ts">
  import DOMPurify from 'dompurify';
  import { t } from '#lib/i18n/index.js';
  import { winstonTips } from '#lib/state/winstonTips.svelte.js';
  import WinstonDialog from './WinstonDialog.svelte';

  function escapeHtml(s: string) {
    return s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
  }
  function formatBody(s: string) {
    const marked = escapeHtml(s)
      .replace(/\*\*(.+?)\*\*/g, '<strong>$1</strong>')
      .replace(/\*(.+?)\*/g, '<em>$1</em>');
    return DOMPurify.sanitize(marked, { ALLOWED_TAGS: ['strong', 'em'], ALLOWED_ATTR: [] });
  }

  const def = $derived(winstonTips.def);
</script>

{#if def}
  <WinstonDialog
    key={winstonTips.activeId}
    title={t(def.titleKey)}
    img={def.img}
    skipLabel={t(def.dismissKey)}
    onSkip={() => winstonTips.dismiss()}
    ctaLabel={def.ctaKey ? t(def.ctaKey) : undefined}
    onCta={() => winstonTips.confirm()}
    onClose={() => winstonTips.dismiss()}
  >
    {@html formatBody(t(def.bodyKey))}
  </WinstonDialog>
{/if}
