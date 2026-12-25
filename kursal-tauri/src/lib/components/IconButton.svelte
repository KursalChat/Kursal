<script lang="ts">
  import type { LucideIcon } from '@lucide/svelte';
  import type { HTMLButtonAttributes } from 'svelte/elements';

  let {
    icon: Icon,
    label,
    size = 16,
    box = 32,
    tone = 'default',
    active = false,
    tooltip = true,
    el = $bindable(null),
    ...rest
  }: {
    icon: LucideIcon;
    label: string;
    size?: number;
    box?: number;
    tone?: 'default' | 'muted' | 'danger';
    active?: boolean;
    tooltip?: boolean;
    el?: HTMLButtonElement | null;
  } & Omit<HTMLButtonAttributes, 'children'> = $props();
</script>

<button
  bind:this={el}
  type="button"
  class={['ib', { active }]}
  data-tone={tone}
  style:--ib-box="{box}px"
  aria-label={label}
  title={tooltip ? label : undefined}
  {...rest}
>
  <Icon {size} />
</button>

<style>
  .ib {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    width: var(--ib-box);
    height: var(--ib-box);
    border-radius: var(--radius-md);
    color: var(--text-secondary);
    transition:
      background var(--transition),
      color var(--transition),
      opacity var(--dur-base) var(--ease-out),
      scale var(--dur-base) var(--ease-spring);
  }
  .ib[data-tone='muted'] {
    color: var(--text-muted);
  }
  .ib.active {
    background: var(--accent-dim);
    color: var(--accent);
  }
  .ib:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }
  @media (hover: hover) {
    .ib:not(:disabled):hover {
      background: var(--bg-hover);
      color: var(--text-primary);
    }
    .ib[data-tone='danger']:not(:disabled):hover {
      background: var(--danger-dim);
      color: var(--danger);
    }
  }
</style>
