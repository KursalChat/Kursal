import { t } from '#lib/i18n/index.js';
import { errorText, parseError } from '#lib/utils/errors.js';

// The core answers a refused card with the reason in the error message.
export function ltcImportErrorText(e: unknown): string {
  const { code, message } = parseError(e);
  const raw = message.toLowerCase();
  if (raw.includes('expired')) return t('addContact.ltc.expiredError');
  if (raw.includes('already used')) return t('addContact.ltc.alreadyUsedError');
  if (raw.includes('already a contact')) return t('addContact.ltc.alreadyContactError');
  if (raw.includes('in progress')) return t('addContact.ltc.inProgressError');
  if (raw.includes('belongs to another contact')) return t('addContact.ltc.peerConflictError');
  if (raw.includes('yourself')) return t('addContact.ltc.selfError');
  if (code === 'network') return t('addContact.ltc.noAnswerError');
  return errorText(e, 'addContact.ltc.invalidFileError');
}
