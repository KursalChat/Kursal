import { browser } from '$app/env';
import { setNotificationPreviewCore, setNotificationDndCore } from '#lib/api/settings.js';
import { readJson, writeJson } from '#lib/utils/storage.js';
import { APP_LOCK_KEY } from '#lib/utils/storage-keys.js';

export type NotificationPreview = 'content' | 'sender' | 'generic' | 'none';

function mirrorPreviewToCore(value: NotificationPreview) {
  void setNotificationPreviewCore(value).catch(() => {});
}

function mirrorDndToCore(d: { enabled: boolean; start: string; end: string }) {
  const spec = d.enabled ? `1|${d.start}|${d.end}` : '';
  void setNotificationDndCore(spec).catch(() => {});
}

export interface DoubleTapReaction {
  enabled: boolean;
  emoji: string;
}

export interface DndSchedule {
  enabled: boolean;
  start: string; // "HH:MM"
  end: string; // "HH:MM"
}

const KEYS = {
  preview: 'kursal_notif_preview',
  dnd: 'kursal_notif_dnd',
  appLock: APP_LOCK_KEY,
  mirrorSelfView: 'kursal_mirror_self_view',
  doubleTap: 'kursal_double_tap_reaction',
};

function createPrefsState() {
  let notificationPreview = $state<NotificationPreview>('content');
  let dnd = $state<DndSchedule>({ enabled: false, start: '22:00', end: '06:00' });
  let appLockBiometric = $state(false);
  let mirrorSelfView = $state(true);
  let doubleTap = $state<DoubleTapReaction>({ enabled: true, emoji: '❤️' });
  let initialized = $state(false);

  function init() {
    if (!browser || initialized) return;
    notificationPreview = readJson<NotificationPreview>(KEYS.preview, 'content');
    dnd = readJson<DndSchedule>(KEYS.dnd, dnd);
    appLockBiometric = readJson<boolean>(KEYS.appLock, false);
    mirrorSelfView = readJson<boolean>(KEYS.mirrorSelfView, true);
    doubleTap = readJson<DoubleTapReaction>(KEYS.doubleTap, doubleTap);
    initialized = true;
    mirrorPreviewToCore(notificationPreview);
    mirrorDndToCore(dnd);
  }

  function setPreview(value: NotificationPreview) {
    notificationPreview = value;
    writeJson(KEYS.preview, value);
    mirrorPreviewToCore(value);
  }

  function setDnd(value: DndSchedule) {
    dnd = value;
    writeJson(KEYS.dnd, value);
    mirrorDndToCore(value);
  }

  function setAppLockBiometric(value: boolean) {
    appLockBiometric = value;
    writeJson(KEYS.appLock, value);
  }

  function toggleMirrorSelfView() {
    mirrorSelfView = !mirrorSelfView;
    writeJson(KEYS.mirrorSelfView, mirrorSelfView);
  }

  function setDoubleTap(value: DoubleTapReaction) {
    doubleTap = value;
    writeJson(KEYS.doubleTap, value);
  }

  return {
    get notificationPreview() {
      return notificationPreview;
    },
    get dnd() {
      return dnd;
    },
    get appLockBiometric() {
      return appLockBiometric;
    },
    get mirrorSelfView() {
      return mirrorSelfView;
    },
    get doubleTap() {
      return doubleTap;
    },
    init,
    setPreview,
    setDnd,
    setAppLockBiometric,
    toggleMirrorSelfView,
    setDoubleTap,
  };
}

export const prefsState = createPrefsState();
