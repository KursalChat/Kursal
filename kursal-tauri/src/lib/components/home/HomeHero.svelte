<script lang="ts">
  import { contactsState } from '#lib/state/contacts.svelte.js';
  import { profileState } from '#lib/state/profile.svelte.js';
  import { networkState } from '#lib/state/network.svelte.js';
  import { t } from '#lib/i18n/index.js';

  let { small = false }: { small?: boolean } = $props();

  const greetingKey = (() => {
    const h = new Date().getHours();
    if (h < 5) return 'home.greetingNight';
    if (h < 12) return 'home.greetingMorning';
    if (h < 18) return 'home.greetingAfternoon';
    return 'home.greetingEvening';
  })();

  const mascot = $derived(small ? 44 : 92);
</script>

<header class={['hero', { small }]}>
  <img
    class="mascot"
    src="/winston.webp"
    alt={t('home.mascotAlt')}
    width={mascot}
    height={mascot}
  />
  <div class="hero-text">
    <h2>{t(greetingKey, { name: profileState.displayName })}</h2>
    <p class="status-line">
      <span class={['net-dot', { off: networkState.initialized && !networkState.online }]}></span>
      {networkState.online ? t('home.statusOnline') : t('home.statusOffline')}
      <span class="sep">·</span>
      {t('home.statusPeers', { n: networkState.peerCount })}
      <span class="sep">·</span>
      {t('home.statusContacts', { n: contactsState.contacts.length })}
    </p>
  </div>
</header>

<style>
  .hero {
    display: flex;
    align-items: center;
    gap: 18px;
    min-width: 0;
    animation: rise 0.4s cubic-bezier(0.22, 1, 0.36, 1) both;
  }
  @media (prefers-reduced-motion: reduce) {
    .hero {
      animation: none;
    }
  }
  .mascot {
    flex-shrink: 0;
    position: relative;
    filter: drop-shadow(0 6px 18px color-mix(in srgb, var(--accent) 30%, transparent));
  }
  .hero-text {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .hero-text h2 {
    font-size: 22px;
    font-weight: 700;
    letter-spacing: -0.015em;
    color: var(--text-primary);
    line-height: 1.2;
  }
  .status-line {
    display: flex;
    align-items: center;
    gap: 7px;
    font-family: var(--font-mono);
    font-size: 11.5px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .net-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--success);
    box-shadow: 0 0 6px color-mix(in srgb, var(--success) 60%, transparent);
    flex-shrink: 0;
  }
  .net-dot.off {
    background: var(--warning);
    box-shadow: none;
  }
  .sep {
    color: var(--border-light);
  }

  .hero.small {
    gap: 12px;
    animation: none;
  }
  .hero.small .hero-text {
    gap: 2px;
  }
  .hero.small h2 {
    font-size: 16px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .hero.small .mascot {
    filter: drop-shadow(0 3px 10px color-mix(in srgb, var(--accent) 30%, transparent));
  }

  @media (max-width: 480px) {
    .hero:not(.small) {
      flex-direction: column;
      align-items: flex-start;
      gap: 12px;
    }
    .hero:not(.small) .mascot {
      width: 76px;
      height: 76px;
    }
  }
</style>
