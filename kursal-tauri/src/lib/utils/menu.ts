import type { LucideIcon } from '@lucide/svelte';

export interface MenuAction {
  id: string;
  label: string;
  icon: LucideIcon;
  danger?: boolean;
  // `shift` lets a destructive action skip its confirmation, like a shift-click.
  run: (opts: { shift: boolean }) => void;
}
