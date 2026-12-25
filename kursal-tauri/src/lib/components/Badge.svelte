<script lang="ts">
  let {
    count,
    capped = false,
    max = 99,
    size = 'md',
    ring = false,
  }: {
    count: number;
    // The real count is past what was loaded, so it can only be shown as "max+".
    capped?: boolean;
    max?: number;
    size?: 'sm' | 'md';
    ring?: boolean;
  } = $props();
</script>

<span class={['badge', { sm: size === 'sm', ring }]}>
  {count > max || capped ? `${max}+` : count}
</span>

<style>
  .badge {
    flex-shrink: 0;
    min-width: 20px;
    height: 20px;
    padding: 0 6px;
    border-radius: 999px;
    background: var(--accent-solid);
    color: var(--on-accent);
    font-size: var(--text-2xs);
    font-weight: 700;
    font-variant-numeric: tabular-nums;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }
  .badge.sm {
    min-width: 18px;
    height: 18px;
    padding: 0 5px;
    font-size: 10px;
  }
  .badge.ring {
    border: 2px solid var(--bg-secondary);
  }
</style>
