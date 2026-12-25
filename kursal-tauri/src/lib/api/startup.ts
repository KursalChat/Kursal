import { invoke } from '@tauri-apps/api/core';
import type { StartupState } from '#lib/types.js';

export const getStartupState = (): Promise<StartupState> => invoke('startup_state');

export const retryStartup = (): Promise<void> => invoke('retry_startup');

export const getStartOverFolder = (): Promise<string> => invoke('start_over_folder');

export const startOver = (): Promise<void> => invoke('start_over');

export const restartApp = (): Promise<void> => invoke('restart_app');
