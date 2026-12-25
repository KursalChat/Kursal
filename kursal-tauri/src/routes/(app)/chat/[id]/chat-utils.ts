import { marked, type Tokens } from 'marked';
import DOMPurify from 'dompurify';
import { convertFileSrc } from '@tauri-apps/api/core';
import { openUrl } from '@tauri-apps/plugin-opener';
import { notifications } from '#lib/state/notifications.svelte.js';
import { notifyError } from '#lib/utils/errors.js';
import { confirmDialog, confirmDialogWithCheckbox } from '#lib/state/confirm.svelte.js';
import { trustedDomainsState } from '#lib/state/trustedDomains.svelte.js';
import { formatCalendarDay, formatTime, isSameDay } from '#lib/utils/dateFormat.svelte.js';
import { encodeUtf8Base64, decodeUtf8Base64 } from '#lib/utils/base64.js';
import { copyText } from '#lib/utils/clipboard.js';
import { truncate, extensionOf, markdownToPlain } from '#lib/utils/text.js';
import { highlightCode } from '#lib/utils/highlight.js';
import { clamp, percent } from '#lib/utils/geometry.js';
import { formatClock } from '#lib/utils/duration.js';
import { t, locale } from '#lib/i18n/index.js';

marked.use({
  extensions: [
    {
      name: 'spoiler',
      level: 'inline',
      start(src: string) {
        const i = src.indexOf('||');
        return i < 0 ? undefined : i;
      },
      tokenizer(this: { lexer: { inlineTokens: (s: string) => Tokens.Generic[] } }, src: string) {
        const match = /^\|\|([\s\S]+?)\|\|/.exec(src);
        if (match) {
          return {
            type: 'spoiler',
            raw: match[0],
            tokens: this.lexer.inlineTokens(match[1]),
          };
        }
      },
      renderer(
        this: { parser: { parseInline: (tokens: Tokens.Generic[]) => string } },
        token: Tokens.Generic
      ) {
        return `<span class="spoiler" tabindex="0">${this.parser.parseInline(token.tokens ?? [])}</span>`;
      },
    },
  ],
});

const LANG_RE = /^[A-Za-z][A-Za-z0-9+#-]{0,14}$/;
const asTyped = () => undefined;

marked.use({
  // These would drop or rewrite what someone typed. Without a token it stays plain text.
  tokenizer: {
    html: asTyped,
    tag: asTyped,
    table: asTyped,
    def: asTyped,
    // A quote needs its space, or ">:(" would become one.
    blockquote: (src: string) => (/^ {0,3}>(?! |\n|$)/.test(src) ? undefined : false),
  },
  renderer: {
    checkbox: ({ checked }: Tokens.Checkbox) => (checked ? '[x] ' : '[ ] '),
    image({ raw, href, title, text }: Tokens.Image) {
      const label = text || href;
      const tokens = [{ type: 'text', raw: label, text: label }];
      return this.link({ type: 'link', raw, href, title, text: label, tokens });
    },
    // Keeps the typed numbers, unless every line says "1.", which asks for a running count.
    list({ ordered, items }: Tokens.List) {
      const numbers = ordered ? items.map((item) => Number.parseInt(item.raw, 10)) : [];
      const typed = numbers.some((n) => n !== 1);
      const body = items.map((item, i) => {
        const value = typed ? ` value="${numbers[i]}"` : '';
        return `<li${value}>${this.parser.parse(item.tokens)}</li>`;
      });
      if (!ordered) return `<ul>${body.join('')}</ul>`;
      const wide = Math.max(items.length, ...numbers) > 9 ? ' class="wide"' : '';
      return `<ol${wide}>${body.join('')}</ol>`;
    },
    code({ text, lang }: { text: string; lang?: string }) {
      const encoded = encodeUtf8Base64(text);
      const language = lang && LANG_RE.test(lang) ? lang.toLowerCase() : '';
      const body = highlightCode(text, language);
      const label = language ? `<span class="md-code-lang">${language}</span>` : '';
      const langAttr = language ? ` class="language-${language}"` : '';
      const copy =
        `<button class="md-code-copy" data-code="${encoded}" aria-label="${t('chat.bubble.copyCodeAria')}">` +
        `<span class="copy-idle">${t('common.copy')}</span>` +
        `<span class="copy-done">${t('common.copied')}</span></button>`;
      return `<div class="md-code"><div class="md-code-bar">${label}${copy}</div><pre><code${langAttr}>${body}</code></pre></div>`;
    },
  },
});

export type MediaKind = 'image' | 'audio' | 'video' | 'other';

const IMAGE_EXT = new Set([
  'png',
  'jpg',
  'jpeg',
  'gif',
  'webp',
  'bmp',
  'svg',
  'avif',
  'heic',
  'heif',
]);
const AUDIO_EXT = new Set(['mp3', 'wav', 'ogg', 'oga', 'm4a', 'aac', 'flac', 'opus', 'weba']);
const VIDEO_EXT = new Set(['mp4', 'webm', 'mov', 'm4v', 'ogv', 'mkv', 'avi']);

export function mediaKindFromFilename(filename: string): MediaKind {
  const ext = extensionOf(filename);
  if (!ext) return 'other';
  if (IMAGE_EXT.has(ext)) return 'image';
  if (AUDIO_EXT.has(ext)) return 'audio';
  if (VIDEO_EXT.has(ext)) return 'video';
  return 'other';
}

const TEXT_EXT = new Set([
  'txt',
  'md',
  'markdown',
  'log',
  'json',
  'yaml',
  'yml',
  'toml',
  'diff',
  'patch',
]);

export function isTextFilename(filename: string): boolean {
  const ext = extensionOf(filename);
  return ext !== '' && TEXT_EXT.has(ext);
}

export interface CallRecord {
  outcome: string;
  durationMs: number;
}

export function isMissedCall(rec: CallRecord): boolean {
  return rec.outcome === 'missed' || rec.outcome === 'declined';
}

type TransferProgress = { bytesTransferred: number; totalBytes: number } | null | undefined;

export function transferPercent(p: TransferProgress): number {
  if (!p || p.totalBytes <= 0) return 0;
  return percent(p.bytesTransferred, p.totalBytes);
}

export function isTransferDone(p: TransferProgress): boolean {
  if (!p || p.totalBytes <= 0) return false;
  return p.bytesTransferred >= p.totalBytes;
}

// Local media URL for a received file. `version` (bumped on `file_received`) busts
// the webview cache, since the element mounts while the destination is still the
// empty preallocated file. The asset protocol routes on the path only, so the query is inert.
const MEDIA_BOX = 320;

export function fitMediaBox(
  w: number | null | undefined,
  h: number | null | undefined
): { width: number; ratio: string } | null {
  if (!w || !h) return null;
  const scale = Math.min(1, MEDIA_BOX / w, MEDIA_BOX / h);
  return { width: Math.max(1, Math.round(w * scale)), ratio: `${w} / ${h}` };
}

export function mediaUrl(path: string, version: number): string {
  const base = convertFileSrc(path);
  return version > 0 ? `${base}?v=${version}` : base;
}

// Places the emoji picker relative to its anchor, preferring above, then below, then
// clamped into the viewport. PICKER_H is the *maximum* height (search shrinks it), so
// the result pins the edge facing the anchor, letting the picker shrink without detaching.
export const PICKER_W = 288;
const PICKER_H = 248;
export interface EmojiPickerPos {
  top: number | null;
  bottom: number | null;
  left: number;
}
export function emojiPickerPosition(anchor: DOMRect, vw: number, vh: number): EmojiPickerPos {
  const margin = 8;
  const spaceAbove = anchor.top;
  const spaceBelow = vh - anchor.bottom;
  let top: number | null = null;
  let bottom: number | null = null;
  if (spaceAbove >= PICKER_H + margin) {
    bottom = vh - anchor.top + margin;
  } else if (spaceBelow >= PICKER_H + margin) {
    top = anchor.bottom + margin;
  } else {
    // Neither side fits: pin to the bottom of the viewport, which keeps the
    // picker's growth/shrink anchored the same way as the "above" case.
    bottom = margin;
  }
  const left = clamp(anchor.left + anchor.width / 2 - PICKER_W / 2, margin, vw - PICKER_W - margin);
  return { top, bottom, left };
}

export function callRecordLabel(rec: CallRecord, direction: string): string {
  switch (rec.outcome) {
    case 'started':
      return t('chat.call.recordStarted');
    case 'completed':
      return t('chat.call.recordCall', { duration: formatClock(rec.durationMs) });
    case 'missed':
      return direction === 'received' ? t('chat.call.missed') : t('chat.call.noAnswer');
    case 'declined':
      return t('chat.call.declined');
    case 'busy':
      return t('chat.call.recordBusy');
    case 'canceled':
      return t('chat.call.recordCanceled');
    default:
      return t('chat.call.recordEnded');
  }
}

export function flatStatusLabel(status: string): string {
  if (status === 'sending') return t('chat.bubble.statusSending');
  if (status === 'queued') return t('chat.bubble.statusQueued');
  if (status === 'queued_in_dht') return t('chat.bubble.statusUploaded');
  if (status === 'delivered') return t('chat.bubble.statusSent');
  if (status === 'offline_delivered') return t('chat.bubble.statusSentOffline');
  if (status === 'read') return t('chat.bubble.statusRead');
  if (status === 'failed') return t('chat.bubble.statusFailed');
  return '';
}

export const MAX_MESSAGE_LENGTH = 10000;

export function isMessageActionable(status: string): boolean {
  return status !== 'sending' && status !== 'failed' && status !== 'queued';
}

export function getMessagePreview(content: string): string {
  const clean = markdownToPlain(content).replace(/\s+/g, ' ').trim();
  if (!clean) return t('chat.bubble.emptyPreview');
  return truncate(clean, 80);
}

export function formatGroupTime(ts: number): string {
  return formatCalendarDay(ts, true);
}

export function formatDaySeparator(ts: number): string {
  return formatCalendarDay(ts);
}

const EMOJI_RE = /^(\p{Emoji_Presentation}|\p{Extended_Pictographic})(‍|️|\p{Emoji_Modifier})*$/u;
const seg = new Intl.Segmenter(undefined, { granularity: 'grapheme' });

export function isEmojiOnly(content: string): { jumbo: boolean; count: number } {
  const trimmed = content.trim();
  if (!trimmed) return { jumbo: false, count: 0 };
  let count = 0;
  for (const { segment } of seg.segment(trimmed)) {
    if (segment.trim() === '') continue;
    if (!EMOJI_RE.test(segment)) return { jumbo: false, count: 0 };
    count++;
    if (count > 3) return { jumbo: false, count };
  }
  return { jumbo: count >= 1 && count <= 3, count };
}

const markdownCache = new Map<string, string>();
const MARKDOWN_CACHE_MAX_CHARS = 500_000;
let markdownCacheChars = 0;

function cacheMarkdown(key: string, html: string): void {
  const prev = markdownCache.get(key);
  if (prev !== undefined) markdownCacheChars -= key.length + prev.length;
  markdownCache.set(key, html);
  markdownCacheChars += key.length + html.length;

  while (markdownCacheChars > MARKDOWN_CACHE_MAX_CHARS) {
    const oldest = markdownCache.keys().next().value;
    if (oldest === undefined) break;
    markdownCacheChars -= oldest.length + markdownCache.get(oldest)!.length;
    markdownCache.delete(oldest);
  }
}

// Wraps occurrences of `term` in <mark> within the text of already-sanitized
// HTML (skips anything inside tags, and treats HTML entities like &amp; as
// atomic so a term such as "amp" can't corrupt them).
const HTML_ENTITY_RE = /&(?:[a-zA-Z][a-zA-Z0-9]*|#\d+|#x[0-9a-fA-F]+);/g;

function highlightPlainText(text: string, re: RegExp): string {
  let out = '';
  let last = 0;
  for (const m of text.matchAll(HTML_ENTITY_RE)) {
    out += text.slice(last, m.index).replace(re, '<mark>$1</mark>') + m[0];
    last = m.index + m[0].length;
  }
  return out + text.slice(last).replace(re, '<mark>$1</mark>');
}

export function highlightTerm(html: string, term: string): string {
  const t = term.trim();
  if (!t) return html;
  const esc = t.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const re = new RegExp(`(${esc})`, 'gi');
  return html.replace(/(<[^>]+>)|([^<]+)/g, (_m, tag, text) =>
    tag ? tag : highlightPlainText(text as string, re)
  );
}

const ALLOWED_TAGS = [
  'p',
  'br',
  'b',
  'i',
  'em',
  'strong',
  'a',
  'pre',
  'code',
  'blockquote',
  'ul',
  'ol',
  'li',
  'del',
  'h1',
  'h2',
  'h3',
  'h4',
  'h5',
  'h6',
  'hr',
  'span',
  'div',
  'button',
];

const ALLOWED_ATTR = ['href', 'class', 'tabindex', 'data-code', 'aria-label', 'value'];

const LINKLESS_TAGS = ALLOWED_TAGS.filter((tag) => tag !== 'a');
const LINKLESS_ATTR = ALLOWED_ATTR.filter((attr) => attr !== 'href');

export function renderMarkdown(
  content: string,
  isEdited: boolean = false,
  withLinks: boolean = true
): string {
  const cacheKey =
    content + (isEdited ? '|e' : '|n') + (withLinks ? '|l' : '|p') + `|${locale.current}`;
  const cached = markdownCache.get(cacheKey);
  if (cached) return cached;

  if (isEmojiOnly(content).jumbo) {
    const escaped = content.trim().replace(/</g, '&lt;').replace(/>/g, '&gt;');
    const sanitized = DOMPurify.sanitize(`<p class="jumbo-emoji">${escaped}</p>`, {
      ALLOWED_TAGS: ['p'],
      ALLOWED_ATTR: ['class'],
    });
    cacheMarkdown(cacheKey, sanitized);
    return sanitized;
  }

  let html = marked.parse(content, {
    async: false,
    gfm: true,
    breaks: true,
  }) as string;

  if (isEdited) {
    const badge = ` <span class="edited-tag">(${t('chat.bubble.edited')})</span>`;
    if (html.endsWith('</p>\n')) html = html.replace(/<\/p>\n$/, `${badge}</p>\n`);
    else if (html.endsWith('</p>')) html = html.replace(/<\/p>$/, `${badge}</p>`);
    else html += badge;
  }

  const sanitized = DOMPurify.sanitize(html, {
    ALLOWED_TAGS: withLinks ? ALLOWED_TAGS : LINKLESS_TAGS,
    ALLOWED_ATTR: withLinks ? ALLOWED_ATTR : LINKLESS_ATTR,
  });
  cacheMarkdown(cacheKey, sanitized);
  return sanitized;
}

// The sent time comes from the sender's MessageId, so it can be forged either way.
// A large gap is usually offline delivery, but is surfaced regardless.
export const DELAYED_RECEIVE_THRESHOLD_MS = 180_000;

export function receivedLabel(msg: {
  direction: string;
  timestamp: number;
  receivedTimestamp: number;
}): string | null {
  if (msg.direction !== 'received') return null;
  if (Math.abs(msg.receivedTimestamp - msg.timestamp) < DELAYED_RECEIVE_THRESHOLD_MS) return null;
  if (isSameDay(msg.receivedTimestamp, msg.timestamp)) return formatTime(msg.receivedTimestamp);
  return formatCalendarDay(msg.receivedTimestamp, true);
}

export function handleMarkdownKeydown(e: KeyboardEvent) {
  if (e.key !== 'Enter' && e.key !== ' ') return;
  const target = e.target as HTMLElement;
  if (!target.classList.contains('spoiler')) return;
  e.preventDefault();
  target.classList.toggle('revealed');
}

export async function handleMarkdownClick(e: MouseEvent) {
  const target = e.target as HTMLElement | null;
  const copyBtn = target?.closest('button.md-code-copy') as HTMLElement | null;
  if (copyBtn) {
    e.preventDefault();
    const enc = copyBtn.getAttribute('data-code') ?? '';
    if (await copyText(decodeUtf8Base64(enc))) {
      copyBtn.classList.add('copied');
      setTimeout(() => copyBtn.classList.remove('copied'), 1200);
    }
    return;
  }
  const anchor = target?.closest('a');
  const spoiler = target?.closest('.spoiler');
  // The first press on a hidden link only reveals it.
  if (spoiler && !(anchor && spoiler.classList.contains('revealed'))) {
    e.preventDefault();
    e.stopPropagation();
    spoiler.classList.toggle('revealed');
    return;
  }
  if (!anchor) return;
  e.preventDefault();
  e.stopPropagation();
  const href = anchor.getAttribute('href');
  if (!href) return;
  try {
    const url = new URL(href, window.location.origin);
    if (!['http:', 'https:', 'mailto:', 'tel:'].includes(url.protocol)) {
      notifications.push(t('chat.bubble.linkConfirm.unsupported'), 'error');
      return;
    }
    const isWeb = url.protocol === 'http:' || url.protocol === 'https:';
    if (isWeb) {
      if (!trustedDomainsState.isTrusted(url.hostname)) {
        const result = await confirmDialogWithCheckbox({
          title: t('chat.bubble.linkConfirm.title'),
          message: t('chat.bubble.linkConfirm.message'),
          detail: url.toString(),
          confirmLabel: t('chat.bubble.linkConfirm.open'),
          cancelLabel: t('chat.bubble.linkConfirm.cancel'),
          tone: 'warning',
          checkbox: {
            label: t('chat.bubble.linkConfirm.trustDomain', { host: url.hostname }),
          },
        });
        if (!result.confirmed) return;
        if (result.checked) trustedDomainsState.trust(url.hostname);
      }
    } else {
      // mailto: or tel:
      const confirmed = await confirmDialog({
        title: t('chat.bubble.linkConfirm.title'),
        message: t('chat.bubble.linkConfirm.appMessage'),
        detail: url.toString(),
        confirmLabel: t('chat.bubble.linkConfirm.open'),
        cancelLabel: t('chat.bubble.linkConfirm.cancel'),
        tone: 'warning',
      });
      if (!confirmed) return;
    }
    await openUrl(url.toString());
  } catch (err) {
    notifyError(err, 'chat.bubble.linkConfirm.error');
  }
}

export async function handleMarkdownAuxClick(e: MouseEvent) {
  if (e.button !== 1 || !(e.target as Element | null)?.closest('a')) return;
  await handleMarkdownClick(e);
}
