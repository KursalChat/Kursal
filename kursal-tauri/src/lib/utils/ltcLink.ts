import { base64ToBytes } from '#lib/utils/base64.js';

const LTC_LINK_PREFIX = 'kursal://ltc/';

export function ltcLinkPayload(text: string): string | null {
  const link = text.trim();
  if (!link.toLowerCase().startsWith(LTC_LINK_PREFIX)) return null;
  return link.slice(LTC_LINK_PREFIX.length).replace(/\s+/g, '');
}

export function decodeLtcPayload(payload: string): number[] {
  const encoded = decodeURIComponent(payload).replace(/-/g, '+').replace(/_/g, '/');
  const padded = encoded.padEnd(Math.ceil(encoded.length / 4) * 4, '=');
  return Array.from(base64ToBytes(padded));
}
