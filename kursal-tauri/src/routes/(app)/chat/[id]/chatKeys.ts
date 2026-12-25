import { overlays } from '#lib/state/overlays.svelte.js';
import { isTyping } from '#lib/utils/isTyping.js';
import { callState } from '#lib/state/call.svelte.js';
import type { ChatContext } from './chatContext.svelte';

const PRESSABLE = 'button, a, summary, audio, video, [role="button"]';

export function chatKeydown({ scroll, search, composer, ui }: ChatContext) {
  return (e: KeyboardEvent) => {
    if (e.defaultPrevented || callState.fullscreen) return;
    if (e.key === 'Escape' && e.shiftKey) {
      e.preventDefault();
      scroll.markCurrentRead();
      return;
    }
    if ((e.metaKey || e.ctrlKey) && e.key === 'f') {
      e.preventDefault();
      search.toggle();
      return;
    }
    if (e.key === 'Escape' && search.open) {
      search.close();
      return;
    }
    if (
      e.key === 'Escape' &&
      !composer.replyingToId &&
      !composer.editingId &&
      !ui.media &&
      !ui.emoji &&
      !overlays.open
    ) {
      e.preventDefault();
      void scroll.jumpToLatest();
      return;
    }
    if (overlays.open) return;

    const list = scroll.listEl;
    if (!isTyping() && list) {
      if (e.key === 'End' || ((e.metaKey || e.ctrlKey) && e.key === 'ArrowDown')) {
        e.preventDefault();
        scroll.scrollToBottom('smooth');
        return;
      }
      if (e.key === 'PageDown' || e.key === 'PageUp') {
        e.preventDefault();
        const dir = e.key === 'PageDown' ? 1 : -1;
        list.scrollBy({ top: dir * list.clientHeight * 0.9, behavior: 'smooth' });
        return;
      }
    }

    // Any printable key while nothing else has focus goes to the composer.
    const input = composer.el;
    if (!input || e.metaKey || e.ctrlKey || e.altKey || e.key.length !== 1) return;
    if (isTyping()) return;
    // Space presses whatever has the focus.
    if (e.key === ' ' && document.activeElement?.closest(PRESSABLE)) return;
    input.focus();
  };
}
