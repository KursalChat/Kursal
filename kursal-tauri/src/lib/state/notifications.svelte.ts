import { viewport } from '#lib/state/viewport.svelte.js';

interface ToastAction {
  label: string;
  onClick: () => void;
}

interface Toast {
  id: string;
  message: string;
  kind: 'info' | 'success' | 'error' | 'warning';
  action?: ToastAction;
  count: number;
}

const MAX_VISIBLE = 3;

function createNotifications() {
  let toasts = $state<Toast[]>([]);
  const timers = new Map<string, ReturnType<typeof setTimeout>>();

  function arm(id: string, duration: number) {
    clearTimeout(timers.get(id));
    timers.set(
      id,
      setTimeout(() => dismiss(id), duration)
    );
  }

  // Toasts with an action stand for distinct operations, so only plain ones merge.
  function push(
    message: string,
    kind: Toast['kind'] = 'info',
    opts?: { action?: ToastAction; duration?: number }
  ): string {
    const duration = opts?.duration ?? 4000;
    if (!opts?.action) {
      const same = toasts.find((t) => !t.action && t.kind === kind && t.message === message);
      if (same) {
        same.count++;
        arm(same.id, duration);
        return same.id;
      }
    }

    const id = crypto.randomUUID();
    toasts.push({ id, message, kind, action: opts?.action, count: 1 });
    arm(id, duration);
    const limit = viewport.compact ? 1 : MAX_VISIBLE;
    while (toasts.length > limit) {
      dismiss((toasts.find((t) => !t.action && t.id !== id) ?? toasts[0]).id);
    }
    return id;
  }

  function dismiss(id: string) {
    clearTimeout(timers.get(id));
    timers.delete(id);
    toasts = toasts.filter((t) => t.id !== id);
  }

  return {
    get toasts() {
      return toasts;
    },
    push,
    dismiss,
  };
}

export const notifications = createNotifications();
