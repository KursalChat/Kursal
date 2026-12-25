<script lang="ts">
  import { appearanceState } from '#lib/state/appearance.svelte.js';

  const ROWS = [
    { sent: false, width: 58 },
    { sent: false, width: 34 },
    { sent: true, width: 46 },
    { sent: false, width: 66 },
    { sent: true, width: 28 },
    { sent: true, width: 52 },
  ];

  const flat = $derived(appearanceState.layout === 'flat');
</script>

<div class="skeleton" aria-hidden="true">
  {#each ROWS as row, i (i)}
    <div
      class={['bone', { sent: row.sent && !flat }]}
      style:width="{row.width}%"
      style:animation-delay="{i * 90}ms"
    ></div>
  {/each}
</div>

<style>
  /* Held back briefly so a fast load never flashes it. */
  .skeleton {
    margin-top: auto;
    display: flex;
    flex-direction: column;
    gap: 8px;
    opacity: 0;
    animation: skeleton-in var(--dur-base) var(--ease-out) 150ms forwards;
  }
  @keyframes skeleton-in {
    to {
      opacity: 1;
    }
  }
  .bone {
    height: 34px;
    max-width: 420px;
    border-radius: var(--radius-md);
    background-color: var(--bubble-bg);
    background-image: linear-gradient(
      90deg,
      transparent,
      color-mix(in srgb, var(--text-primary) 6%, transparent),
      transparent
    );
    background-size: 200% 100%;
    animation: bone-shimmer 1.4s linear infinite;
  }
  .bone.sent {
    align-self: flex-end;
    background-color: color-mix(in srgb, var(--accent) 35%, var(--bubble-bg));
  }
  @keyframes bone-shimmer {
    from {
      background-position: 200% 0;
    }
    to {
      background-position: -200% 0;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .bone {
      animation: none;
    }
  }
</style>
