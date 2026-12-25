import { describe, it, expect } from 'vitest';
import { bytesToBase64Url } from './base64';
import { decodeLtcPayload, ltcLinkPayload } from './ltcLink';

describe('ltcLinkPayload', () => {
  it('reads a pasted link, even when it was wrapped over several lines', () => {
    expect(ltcLinkPayload('  kursal://ltc/ab_-\ncd ')).toBe('ab_-cd');
  });

  it('ignores one-time code links and plain words', () => {
    expect(ltcLinkPayload('kursal://otp/one%20two')).toBeNull();
    expect(ltcLinkPayload('one two three')).toBeNull();
  });
});

describe('decodeLtcPayload', () => {
  it('restores the bytes a contact card link was made from', () => {
    const bytes = [251, 255, 191, 0, 62, 63, 7];
    expect(decodeLtcPayload(bytesToBase64Url(bytes))).toEqual(bytes);
  });
});
