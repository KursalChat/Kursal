const FOCUSABLE =
  'a[href],button:not([disabled]),textarea:not([disabled]),input:not([disabled]),select:not([disabled]),[tabindex]:not([tabindex="-1"])';

// Attachment: keeps Tab focus cycling inside `node` while mounted.
// `returnFocus` restores focus to the previously focused element on destroy.
export function trapFocus({ returnFocus = true }: { returnFocus?: boolean } = {}) {
  return (node: HTMLElement) => {
    const previouslyFocused = document.activeElement as HTMLElement | null;

    function focusables(): HTMLElement[] {
      return Array.from(node.querySelectorAll<HTMLElement>(FOCUSABLE)).filter(
        (el) => el.offsetParent !== null || el === document.activeElement
      );
    }

    function focusFirst() {
      if (node.contains(document.activeElement)) return;
      const els = focusables();
      (els[0] ?? node).focus();
    }

    function onKeydown(e: KeyboardEvent) {
      if (e.key !== 'Tab') return;
      const els = focusables();
      if (els.length === 0) {
        e.preventDefault();
        node.focus();
        return;
      }
      const first = els[0];
      const last = els[els.length - 1];
      const current = document.activeElement as HTMLElement;
      if (e.shiftKey && (current === first || current === node || !node.contains(current))) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && current === last) {
        e.preventDefault();
        first.focus();
      }
    }

    node.addEventListener('keydown', onKeydown);
    requestAnimationFrame(focusFirst);

    return () => {
      node.removeEventListener('keydown', onKeydown);
      // Leave focus alone when something outside already took it, like a field opened from a menu row.
      const current = document.activeElement;
      const orphaned = !current || current === document.body || node.contains(current);
      if (returnFocus && orphaned) previouslyFocused?.focus?.();
    };
  };
}
