import { t } from '#lib/i18n/index.js';
import type { CameraInfo } from '#lib/types.js';

// Android has no localised camera name, so it sends the facing and no label.
export function cameraName(cam: CameraInfo): string {
  if (cam.label) return cam.label;
  if (cam.facing === 'user') return t('chat.call.cameraFront');
  if (cam.facing === 'environment') return t('chat.call.cameraBack');
  return t('chat.call.cameraNumbered', { id: cam.id });
}
