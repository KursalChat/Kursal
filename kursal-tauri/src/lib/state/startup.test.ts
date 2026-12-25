import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { StartupState } from '#lib/types.js';

const mocks = vi.hoisted(() => ({
  getStartupState: vi.fn(),
  retryStartup: vi.fn(),
  startOver: vi.fn(),
  announce: (_: unknown) => {},
}));

vi.mock('#lib/api/startup.js', () => mocks);

vi.mock('#lib/api/events.js', () => ({
  listenTo: async (_name: string, handler: (payload: unknown) => void) => {
    mocks.announce = handler;
    return () => {};
  },
}));

vi.mock('#lib/utils/log.js', () => ({
  log: { debug: vi.fn(), info: vi.fn(), warn: vi.fn(), error: vi.fn() },
}));

const failed: StartupState = { state: 'failed', code: 'wrong_key', detail: 'mismatch' };

async function freshState() {
  vi.resetModules();
  const { startupState } = await import('./startup.svelte');
  return startupState;
}

describe('startupState', () => {
  beforeEach(() => {
    mocks.getStartupState.mockReset();
    mocks.startOver.mockReset();
  });

  it('keeps an announced state over an older answer', async () => {
    let answer = (_: StartupState) => {};
    mocks.getStartupState.mockReturnValue(new Promise((resolve) => (answer = resolve)));
    const state = await freshState();
    state.init();
    await vi.waitFor(() => expect(mocks.getStartupState).toHaveBeenCalled());

    mocks.announce({ state: 'ready' });
    answer({ state: 'starting' });
    await Promise.resolve();

    expect(state.ready).toBe(true);
  });

  it('never gets ready on a page that is about to start over', async () => {
    let refuse = (_: Error) => {};
    mocks.getStartupState.mockResolvedValue(failed);
    mocks.startOver.mockReturnValue(new Promise((_, reject) => (refuse = reject)));
    const state = await freshState();
    state.init();
    await vi.waitFor(() => expect(state.failure).toEqual(failed));

    const started = state.startFresh();
    mocks.announce({ state: 'ready' });
    expect(state.ready).toBe(false);

    refuse(new Error('locked file'));
    await expect(started).rejects.toThrow('locked file');
    expect(state.failure).toEqual(failed);
  });
});
