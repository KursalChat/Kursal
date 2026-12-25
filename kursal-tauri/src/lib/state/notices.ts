import { isMobile } from '#lib/api/window.js';
import { restartApp } from '#lib/api/startup.js';
import { t } from '#lib/i18n/index.js';
import { confirmDialog } from '#lib/state/confirm.svelte.js';
import { notifications } from '#lib/state/notifications.svelte.js';
import { notifyError } from '#lib/utils/errors.js';
import type { NoticePayload } from '#lib/types.js';

const TOAST_MS = 8000;

function noticeText(code: string, params: NoticePayload['params']): string {
  const key = `notices.${code}`;
  const text = t(key, params);
  return text === key ? t('errors.unknown') : text;
}

export async function showNotice({ code, level, params }: NoticePayload): Promise<void> {
  if (level === 'minor') {
    notifications.push(noticeText(code, params), 'warning', { duration: TOAST_MS });
    return;
  }

  const title = t('error.title');
  if (code === 'save_failed' && !isMobile) {
    const restart = await confirmDialog({
      title,
      message: noticeText(code, params),
      confirmLabel: t('notices.restart'),
      cancelLabel: t('notices.later'),
      tone: 'warning',
    });
    if (restart) await restartApp().catch(notifyError);
    return;
  }

  await confirmDialog({
    title,
    message: noticeText(code === 'save_failed' ? 'save_failed_mobile' : code, params),
    confirmLabel: t('common.close'),
    tone: 'warning',
    hideCancel: true,
  });
}
