import { describe, it, expect, vi } from 'vitest';
import { decodeUtf8Base64 } from '#lib/utils/base64.js';

// chat-utils pulls Tauri/state/i18n deps for its click handler; stub them so
// the pure rendering/formatting helpers can be tested in isolation. marked and
// DOMPurify are intentionally NOT mocked - sanitization is what we verify.
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({
  convertFileSrc: (p: string) => `asset://localhost/${encodeURIComponent(p)}`,
}));
vi.mock('#lib/state/notifications.svelte.js', () => ({
  notifications: { push: vi.fn() },
}));
vi.mock('#lib/state/confirm.svelte.js', () => ({
  confirmDialog: vi.fn(),
  confirmDialogWithCheckbox: vi.fn(),
}));
vi.mock('#lib/state/trustedDomains.svelte.js', () => ({
  trustedDomainsState: { isTrusted: () => true, trust: vi.fn() },
}));
vi.mock('#lib/i18n', () => ({
  t: (k: string) => k,
  dateLocale: () => 'en',
  locale: { current: 'en' },
}));

const {
  renderMarkdown,
  mediaKindFromFilename,
  getMessagePreview,
  isEmojiOnly,
  isMissedCall,
  transferPercent,
  isTransferDone,
  emojiPickerPosition,
  receivedLabel,
  isMessageActionable,
} = await import('./chat-utils');

const { formatFileSize } = await import('#lib/utils/bytes.js');
const { midTruncate } = await import('#lib/utils/text.js');
const { formatFullTimestamp } = await import('#lib/utils/dateFormat.svelte.js');

describe('isMessageActionable', () => {
  it('blocks messages that have not reached the peer', () => {
    for (const s of ['sending', 'queued', 'failed']) {
      expect(isMessageActionable(s)).toBe(false);
    }
  });
  it('allows stored and delivered messages', () => {
    for (const s of ['queued_in_dht', 'delivered', 'offline_delivered', 'read']) {
      expect(isMessageActionable(s)).toBe(true);
    }
  });
});

describe('receivedLabel', () => {
  it('returns null for a small sent/received gap', () => {
    expect(
      receivedLabel({ direction: 'received', timestamp: 0, receivedTimestamp: 30_000 })
    ).toBeNull();
  });
  it('returns a label for a delayed received message', () => {
    expect(
      receivedLabel({ direction: 'received', timestamp: 0, receivedTimestamp: 600_000 })
    ).not.toBeNull();
  });
  it('returns a label for a future-dated received message', () => {
    expect(
      receivedLabel({ direction: 'received', timestamp: 600_000, receivedTimestamp: 0 })
    ).not.toBeNull();
  });
  it('returns null for sent messages regardless of gap', () => {
    expect(
      receivedLabel({ direction: 'sent', timestamp: 0, receivedTimestamp: 120_000 })
    ).toBeNull();
  });
});

describe('renderMarkdown (sanitization)', () => {
  it('renders basic markdown', () => {
    const out = renderMarkdown('**bold**');
    expect(out).toContain('<strong>bold</strong>');
  });

  it('escapes raw <script> so no executable tag survives', () => {
    const out = renderMarkdown('<script>alert(1)</script>');
    expect(out).not.toContain('<script');
    expect(out).toContain('&lt;script&gt;');
  });

  it('neutralizes raw HTML img injection (rendered as text, not a tag)', () => {
    const out = renderMarkdown('<img src=x onerror=alert(1)>');
    expect(out).not.toContain('<img');
    expect(out).toContain('&lt;img');
  });

  it('strips javascript: links', () => {
    const out = renderMarkdown('[x](javascript:alert(1))');
    expect(out).not.toContain('javascript:');
  });

  it('keeps safe https links', () => {
    const out = renderMarkdown('[k](https://kursal.chat)');
    expect(out).toContain('href="https://kursal.chat"');
  });

  it('appends an edited badge when isEdited', () => {
    const out = renderMarkdown('hi', true);
    expect(out).toContain('edited-tag');
  });

  it('rejects a fence info string that tries to close the class attribute', () => {
    const out = renderMarkdown('```js" style="position:fixed;inset:0\ncode\n```');
    expect(out).not.toContain('style=');
    expect(out).not.toContain('position:fixed');
  });

  it('round-trips code block text through the copy payload', () => {
    const out = renderMarkdown('```\n<script> && "quotes"\n```');
    const encoded = /data-code="([^"]*)"/.exec(out)?.[1] ?? '';
    expect(decodeUtf8Base64(encoded)).toBe('<script> && "quotes"');
  });

  it('never emits a style attribute', () => {
    const out = renderMarkdown('**bold** [k](https://kursal.chat)\n\n```js\ncode\n```');
    expect(out).not.toContain('style');
  });

  it('keeps a plain language tag', () => {
    const out = renderMarkdown('```js\ncode\n```');
    expect(out).toContain('class="language-js"');
  });

  it('drops language tags over ten characters', () => {
    const out = renderMarkdown('```asuperlongnamethatdefinitlydoesntfithere\ncode\n```');
    expect(out).not.toContain('language-');
  });

  it('drops anchors when links are disabled, keeping the label as text', () => {
    const out = renderMarkdown('[click me](https://evil.example)', false, false);
    expect(out).not.toContain('<a');
    expect(out).not.toContain('href');
    expect(out).toContain('click me');
  });

  it('caches link and linkless renders separately', () => {
    const md = '[k](https://kursal.chat)';
    expect(renderMarkdown(md, false, true)).toContain('<a');
    expect(renderMarkdown(md, false, false)).not.toContain('<a');
    expect(renderMarkdown(md, false, true)).toContain('<a');
  });
});

describe('renderMarkdown (keeps what was typed)', () => {
  it('keeps list numbers', () => {
    expect(renderMarkdown('3. yes')).toContain('<li value="3">yes</li>');
    expect(renderMarkdown('1. yes\n3. no')).toContain('<li value="3">no</li>');
    expect(renderMarkdown('1. a\n1. b')).not.toContain('value');
  });

  it('shows comparisons, emoticons and tables as text', () => {
    expect(renderMarkdown('`a < b`')).toContain('<code>a &lt; b</code>');
    expect(renderMarkdown('>:( no')).not.toContain('<blockquote>');
    expect(renderMarkdown('| a |\n|---|\n| 1 |')).toContain('|---|');
    expect(renderMarkdown('- [x] done')).toContain('[x] done');
  });

  it('renders a quote', () => {
    expect(renderMarkdown('> quote')).toContain('<blockquote>');
  });

  it('turns a picture into a link instead of an empty bubble', () => {
    const out = renderMarkdown('![](https://kursal.chat/a.png)');
    expect(out).toContain('href="https://kursal.chat/a.png"');
    expect(out).not.toContain('<img');
  });
});

describe('pure helpers', () => {
  it('classifies media by extension', () => {
    expect(mediaKindFromFilename('a.png')).toBe('image');
    expect(mediaKindFromFilename('a.mp3')).toBe('audio');
    expect(mediaKindFromFilename('a.mp4')).toBe('video');
    expect(mediaKindFromFilename('a.txt')).toBe('other');
    expect(mediaKindFromFilename('noext')).toBe('other');
  });

  it('formats file sizes', () => {
    expect(formatFileSize(0)).toBe('');
    expect(formatFileSize(512)).toBe('512 B');
    expect(formatFileSize(2048)).toBe('2.0 KB');
  });

  it('previews and truncates message content', () => {
    expect(getMessagePreview('   ')).toBe('chat.bubble.emptyPreview');
    expect(getMessagePreview('hello   world')).toBe('hello world');
    expect(getMessagePreview('x'.repeat(100)).endsWith('…')).toBe(true);
  });

  it('strips markdown and hides spoilers in previews', () => {
    expect(getMessagePreview('**bold** and _it_ ~~gone~~')).toBe('bold and it gone');
    expect(getMessagePreview('see [docs](https://x.y) `code`')).toBe('see docs code');
    expect(getMessagePreview('# Title\n> quote\n- item')).toBe('Title quote item');
    expect(getMessagePreview('3. yes')).toBe('3. yes');
    expect(getMessagePreview('the end is ||secret||')).toBe('the end is ▒▒▒');
    expect(getMessagePreview('snake_case_name stays')).toBe('snake_case_name stays');
  });

  it('mid-truncates long filenames keeping the extension', () => {
    const out = midTruncate('a-really-long-file-name-here.pdf', 20);
    expect(out.length).toBeLessThanOrEqual(20);
    expect(out).toContain('…');
    expect(out.endsWith('.pdf')).toBe(true);
  });
});

describe('isEmojiOnly', () => {
  it('flags 1-3 bare emoji', () => {
    expect(isEmojiOnly('😀').jumbo).toBe(true);
    expect(isEmojiOnly('😀🎉🔥').jumbo).toBe(true);
    expect(isEmojiOnly('👋🏽').jumbo).toBe(true); // toned counts as one
  });
  it('rejects text + emoji', () => {
    expect(isEmojiOnly('hi 😀').jumbo).toBe(false);
  });
  it('rejects 4+ emoji', () => {
    expect(isEmojiOnly('😀😀😀😀').jumbo).toBe(false);
  });
  it('rejects empty', () => {
    expect(isEmojiOnly('   ').jumbo).toBe(false);
  });
});

describe('formatFullTimestamp', () => {
  it('formats an absolute date-time string', () => {
    const s = formatFullTimestamp(new Date(2026, 5, 21, 14, 32).getTime());
    expect(s).toMatch(/2026/);
    expect(s).toMatch(/14|2:32|32/);
  });
});

describe('isMissedCall', () => {
  it('flags missed and declined as missed', () => {
    expect(isMissedCall({ outcome: 'missed', durationMs: 0 })).toBe(true);
    expect(isMissedCall({ outcome: 'declined', durationMs: 0 })).toBe(true);
  });
  it('does not flag completed or started calls', () => {
    expect(isMissedCall({ outcome: 'completed', durationMs: 5000 })).toBe(false);
    expect(isMissedCall({ outcome: 'started', durationMs: 0 })).toBe(false);
  });
});

describe('transfer progress', () => {
  it('returns 0% / not-done for missing or zero-total progress', () => {
    for (const p of [null, undefined, { bytesTransferred: 5, totalBytes: 0 }]) {
      expect(transferPercent(p)).toBe(0);
      expect(isTransferDone(p)).toBe(false);
    }
  });
  it('computes a clamped, rounded percentage', () => {
    expect(transferPercent({ bytesTransferred: 50, totalBytes: 200 })).toBe(25);
    expect(transferPercent({ bytesTransferred: 999, totalBytes: 200 })).toBe(100);
  });
  it('marks done only when fully transferred', () => {
    expect(isTransferDone({ bytesTransferred: 199, totalBytes: 200 })).toBe(false);
    expect(isTransferDone({ bytesTransferred: 200, totalBytes: 200 })).toBe(true);
  });
});

describe('emojiPickerPosition', () => {
  const rect = (over: Partial<DOMRect>): DOMRect => ({
    top: 0,
    left: 0,
    right: 0,
    bottom: 0,
    width: 0,
    height: 0,
    x: 0,
    y: 0,
    toJSON: () => ({}),
    ...over,
  });

  it('pins the bottom edge to the anchor when placed above', () => {
    const pos = emojiPickerPosition(
      rect({ top: 400, bottom: 430, left: 500, width: 40 }),
      1000,
      800
    );
    // Bottom-anchored so shrinking on search keeps the picker against the
    // message instead of leaving it floating.
    expect(pos.top).toBeNull();
    expect(pos.bottom).toBe(800 - 400 + 8);
  });

  it('falls below when there is no room above', () => {
    const pos = emojiPickerPosition(rect({ top: 10, bottom: 40, left: 500, width: 40 }), 1000, 800);
    expect(pos.bottom).toBeNull();
    expect(pos.top).toBe(40 + 8);
  });

  it('pins to the viewport bottom when neither side fits', () => {
    const pos = emojiPickerPosition(
      rect({ top: 120, bottom: 150, left: 500, width: 40 }),
      1000,
      300
    );
    expect(pos.top).toBeNull();
    expect(pos.bottom).toBe(8);
  });

  it('clamps horizontally into the viewport', () => {
    const pos = emojiPickerPosition(
      rect({ top: 400, bottom: 430, left: 990, width: 10 }),
      1000,
      800
    );
    expect(pos.left).toBe(1000 - 288 - 8);
    expect(pos.left).toBeGreaterThanOrEqual(8);
  });
});
