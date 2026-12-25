import { getCurrentWindow } from '@tauri-apps/api/window';

function createAppFocusState() {
  let nativeFocused = $state(true);
  let visible = $state(true);
  // The lock screen covers an app that still has the window's focus.
  let locked = $state(false);

  function syncVisible() {
    visible = document.visibilityState === 'visible';
  }

  function init(): () => void {
    syncVisible();
    document.addEventListener('visibilitychange', syncVisible);

    let stopped = false;
    let unlistenFocus: (() => void) | null = null;
    const win = getCurrentWindow();
    void win
      .isFocused()
      .then((f) => {
        if (!stopped) nativeFocused = f;
      })
      .catch(() => {});
    void win
      .onFocusChanged(({ payload }) => (nativeFocused = payload))
      .then((fn) => (stopped ? fn() : (unlistenFocus = fn)))
      .catch(() => {});

    return () => {
      stopped = true;
      unlistenFocus?.();
      document.removeEventListener('visibilitychange', syncVisible);
    };
  }

  return {
    get focused() {
      return nativeFocused && visible && !locked;
    },
    get locked() {
      return locked;
    },
    setLocked: (value: boolean) => {
      locked = value;
    },
    init,
  };
}

export const appFocusState = createAppFocusState();
