import { trackRate, type TransferRate } from '#lib/utils/transferRate.js';

type Progress = { bytesTransferred: number; totalBytes: number; rate: TransferRate };

export function createTransfers() {
  let progress = $state<Record<string, Progress>>({});
  const cancelled = new Set<string>();
  // Bumped when a received file finishes writing. A re-download lands on the same
  // path, so folding this into the media URL stops the webview reusing its old copy.
  let mediaVersions = $state<Record<string, number>>({});

  const hasActive = $derived(
    Object.values(progress).some((p) => p.totalBytes > 0 && p.bytesTransferred < p.totalBytes)
  );

  function setTransferProgress(transferId: string, bytesTransferred: number, totalBytes: number) {
    if (cancelled.has(transferId)) return;
    const rate = trackRate(progress[transferId]?.rate, bytesTransferred, totalBytes, Date.now());
    progress[transferId] = { bytesTransferred, totalBytes, rate };
  }

  function transferProgressFor(transferId: string): Progress | null {
    return progress[transferId] ?? null;
  }

  function clearTransferProgress(transferId: string) {
    if (!progress[transferId]) return;
    const copy = { ...progress };
    delete copy[transferId];
    progress = copy;
  }

  function markTransferCancelled(transferId: string) {
    cancelled.add(transferId);
    clearTransferProgress(transferId);
  }

  function clearTransferCancelled(transferId: string) {
    cancelled.delete(transferId);
  }

  function isTransferCancelled(transferId: string): boolean {
    return cancelled.has(transferId);
  }

  function markMediaReady(contactId: string, messageId: string) {
    const key = `${contactId}:${messageId}`;
    mediaVersions[key] = (mediaVersions[key] ?? 0) + 1;
  }

  function mediaVersionFor(contactId: string, messageId: string): number {
    return mediaVersions[`${contactId}:${messageId}`] ?? 0;
  }

  function clearForContact(contactId: string) {
    const prefix = `${contactId}:`;
    Object.keys(mediaVersions)
      .filter((k) => k.startsWith(prefix))
      .forEach((k) => delete mediaVersions[k]);
  }

  function clearAll() {
    Object.keys(progress).forEach((k) => delete progress[k]);
    Object.keys(mediaVersions).forEach((k) => delete mediaVersions[k]);
  }

  return {
    setTransferProgress,
    transferProgressFor,
    clearTransferProgress,
    markTransferCancelled,
    clearTransferCancelled,
    isTransferCancelled,
    markMediaReady,
    mediaVersionFor,
    get hasActive() {
      return hasActive;
    },
    clearForContact,
    clearAll,
  };
}
