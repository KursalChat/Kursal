import { listenTo } from '#lib/api/events.js';
import { getStartupState, retryStartup, startOver } from '#lib/api/startup.js';
import { parseError } from '#lib/utils/errors.js';
import type { StartupFailure, StartupState } from '#lib/types.js';

function createStartupState() {
  let phase = $state<StartupState['state']>('starting');
  // Stays while a retry runs, so the page doesn't blink.
  let failure = $state<StartupFailure | null>(null);
  let failedAttempts = $state(0);
  let heard = false;
  let startingOver = false;

  function apply(next: StartupState) {
    if (startingOver) return;
    if (next.state === 'failed') {
      if (phase !== 'failed') failedAttempts += 1;
      failure = next;
    }
    phase = next.state;
  }

  function fail(e: unknown) {
    apply({ state: 'failed', code: 'other', detail: parseError(e).message });
  }

  // An event heard while the answer was on its way is newer than the answer.
  async function read() {
    heard = false;
    const current = await getStartupState();
    if (!heard) apply(current);
  }

  function init(): () => void {
    const listening = listenTo('startup_state', (next) => {
      heard = true;
      apply(next);
    });
    void listening.then(read).catch(fail);
    return () => void listening.then((stop) => stop()).catch(() => {});
  }

  async function retry() {
    if (phase !== 'failed') return;
    phase = 'starting';
    try {
      await retryStartup();
      await read();
    } catch (e) {
      fail(e);
    }
  }

  // The reload keeps anything in memory from reaching the new account.
  async function startFresh() {
    startingOver = true;
    try {
      await startOver();
    } catch (e) {
      startingOver = false;
      throw e;
    }
    localStorage.clear();
    sessionStorage.clear();
    window.location.replace('/');
  }

  return {
    get ready() {
      return phase === 'ready';
    },
    get busy() {
      return phase === 'starting';
    },
    get failure() {
      return failure;
    },
    get failedAttempts() {
      return failedAttempts;
    },
    init,
    retry,
    startFresh,
  };
}

export const startupState = createStartupState();
