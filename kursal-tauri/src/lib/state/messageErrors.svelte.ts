import { page } from '$app/state';
import { notifications } from '#lib/state/notifications.svelte.js';
import { errorText, parseError } from '#lib/utils/errors.js';
import { log } from '#lib/utils/log.js';

const SHOW_MS = 6000;

interface MessageRef {
  id: string;
  contactId: string;
}

function createMessageErrors() {
  let errors = $state<Record<string, string>>({});
  const timers = new Map<string, ReturnType<typeof setTimeout>>();

  function clear(messageId: string) {
    clearTimeout(timers.get(messageId));
    timers.delete(messageId);
    delete errors[messageId];
  }

  // Outside the message's own chat there is no bubble to carry it, so it falls back to a toast.
  function report(msg: MessageRef, text: string) {
    if (page.params.id !== msg.contactId) {
      notifications.push(text, 'error');
      return;
    }
    clearTimeout(timers.get(msg.id));
    errors[msg.id] = text;
    timers.set(
      msg.id,
      setTimeout(() => clear(msg.id), SHOW_MS)
    );
  }

  function fail(msg: MessageRef, e: unknown, fallbackKey: string) {
    log.error(parseError(e).message, e);
    report(msg, errorText(e, fallbackKey));
  }

  return {
    get: (messageId: string): string | undefined => errors[messageId],
    report,
    fail,
    clear,
  };
}

export const messageErrors = createMessageErrors();
