import { browser } from '$app/env';
import { listen } from '@tauri-apps/api/event';
import {
  listCameras,
  openVideoTxChannel,
  refreshCameraRotation,
  requestLocalKeyframe,
  startAudioTest,
  startCameraTest,
  stopAudioTest,
  stopCameraTest,
} from '#lib/api/call.js';
import { ensurePermission } from '#lib/api/permissions.js';
import { VideoReceiver, videoSupported } from '#lib/call/video.js';
import { notifications } from '#lib/state/notifications.svelte.js';
import { notifyError } from '#lib/utils/errors.js';
import { t } from '#lib/i18n/index.js';
import type { AudioTestPayload, CameraInfo } from '#lib/types.js';

type AudioTestStatus = 'idle' | 'starting' | 'recording' | 'playing';

function createDeviceTestState() {
  let audioStatus = $state<AudioTestStatus>('idle');
  let audioLevel = $state(0);
  let cameraActive = $state(false);
  let cameraStarting = $state(false);
  let cameras = $state<CameraInfo[]>([]);
  let cameraId = $state<string | null>(null);
  const facing = $derived(cameras.find((c) => c.id === cameraId)?.facing ?? null);
  const receiver = videoSupported() ? new VideoReceiver() : null;
  let frameSink: ((f: VideoFrame, rotation: number) => void) | null = null;
  let lastKeyframeReq = 0;
  let listening = false;
  let audioRun = 0;
  let cameraRun = 0;

  if (receiver) {
    receiver.onFrame = (frame, rotation) => {
      if (frameSink) frameSink(frame, rotation);
      else frame.close();
    };
    receiver.onNeedsKeyframe = () => {
      const now = Date.now();
      if (now - lastKeyframeReq < 1000) return;
      lastKeyframeReq = now;
      void requestLocalKeyframe().catch(() => {});
    };
    receiver.onFatal = () => {
      void stopCamera();
      notifications.push(t('chat.call.videoUnavailableToast'), 'error');
    };
  }

  async function listenOnce() {
    if (!browser || listening) return;
    listening = true;
    await listen<AudioTestPayload>('audio_test', (e) => {
      if (audioStatus === 'idle' || audioStatus === 'starting') return;
      if (e.payload.phase === 'done') {
        audioStatus = 'idle';
        audioLevel = 0;
        return;
      }
      audioStatus = e.payload.phase;
      audioLevel = e.payload.level;
    });
  }

  async function startAudio() {
    if (audioStatus !== 'idle') return;
    const run = ++audioRun;
    const live = () => run === audioRun;
    audioStatus = 'starting';
    try {
      if (!(await ensurePermission('microphone'))) {
        if (!live()) return;
        audioStatus = 'idle';
        notifications.push(t('chat.call.micDeniedToast'), 'error');
        return;
      }
      await listenOnce();
      if (!live()) return;
      await startAudioTest();
      if (!live()) {
        if ((audioStatus as AudioTestStatus) === 'idle') await stopAudioTest().catch(() => {});
        return;
      }
      audioStatus = 'recording';
    } catch (e) {
      if (!live()) return;
      audioStatus = 'idle';
      notifyError(e);
    }
  }

  async function stopAudio() {
    audioRun++;
    if (audioStatus === 'idle') return;
    audioStatus = 'idle';
    audioLevel = 0;
    await stopAudioTest().catch(() => {});
  }

  async function refreshCameras() {
    try {
      cameras = await listCameras();
    } catch {
      cameras = [];
    }
  }

  async function startCamera(id: string | null = cameraId) {
    if (!receiver || cameraStarting) return;
    const run = ++cameraRun;
    const live = () => run === cameraRun;
    cameraStarting = true;
    try {
      if (!(await ensurePermission('camera'))) {
        if (live()) notifications.push(t('chat.call.cameraDeniedToast'), 'error');
        return;
      }
      if (!live()) return;
      receiver.close();
      await openVideoTxChannel((bytes) => receiver.push(bytes));
      if (!live()) return;
      const angle = typeof screen !== 'undefined' ? (screen.orientation?.angle ?? 0) : 0;
      await refreshCameraRotation(angle).catch(() => {});
      if (!live()) return;
      const preview = await startCameraTest(id);
      if (!live()) {
        if (!cameraStarting && !cameraActive) await stopCameraTest().catch(() => {});
        return;
      }
      receiver.configure(preview.codec, preview.width, preview.height);
      cameraId = preview.cameraId;
      cameraActive = true;
      void refreshCameras();
    } catch (e) {
      if (!live()) return;
      receiver.close();
      cameraActive = false;
      notifyError(e);
    } finally {
      if (live()) cameraStarting = false;
    }
  }

  async function stopCamera() {
    cameraRun++;
    if (!cameraActive && !cameraStarting) return;
    cameraActive = false;
    cameraStarting = false;
    receiver?.close();
    await stopCameraTest().catch(() => {});
  }

  async function selectCamera(id: string) {
    if (id === cameraId) return;
    cameraId = id;
    if (cameraActive) await startCamera(id);
  }

  function setFrameSink(cb: ((f: VideoFrame, rotation: number) => void) | null) {
    frameSink = cb;
  }

  async function stopAll() {
    await Promise.all([stopAudio(), stopCamera()]);
  }

  return {
    get audioStatus() {
      return audioStatus;
    },
    get audioLevel() {
      return audioLevel;
    },
    get cameraSupported() {
      return receiver !== null;
    },
    get cameraActive() {
      return cameraActive;
    },
    get cameraStarting() {
      return cameraStarting;
    },
    get cameras() {
      return cameras;
    },
    get cameraId() {
      return cameraId;
    },
    get facing() {
      return facing;
    },
    startAudio,
    stopAudio,
    startCamera,
    stopCamera,
    selectCamera,
    refreshCameras,
    setFrameSink,
    stopAll,
  };
}

export const deviceTestState = createDeviceTestState();
