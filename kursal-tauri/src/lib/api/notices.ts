import { invoke } from '@tauri-apps/api/core';

export const noticesReady = (): Promise<void> => invoke('notices_ready');
