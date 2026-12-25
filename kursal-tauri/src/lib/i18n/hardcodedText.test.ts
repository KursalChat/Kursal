import { describe, expect, it } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { parse } from 'svelte/compiler';

const SRC = join(process.cwd(), 'src');
// The dev-only mock backend panel never ships.
const SKIP_DIRS = ['lib/mock/'];
const TEXT_ATTRIBUTES = new Set(['aria-label', 'title', 'placeholder', 'alt', 'label']);
const LETTER = /\p{L}/u;
// Units, product names and credited people: identical in every language.
const ALLOWED = new Set([
  'v',
  's',
  'ms',
  '/s',
  'kHz',
  'Kursal',
  'Winston',
  'Kodeur_Kubik',
  'Arlo',
  'ChoosingBerry',
]);

interface Hit {
  file: string;
  line: number;
  text: string;
}

function svelteFiles(): string[] {
  return (readdirSync(SRC, { recursive: true }) as string[])
    .filter((f) => f.endsWith('.svelte'))
    .map((f) => f.replaceAll('\\', '/'))
    .filter((f) => !SKIP_DIRS.some((d) => f.startsWith(d)));
}

function lineAt(source: string, offset: number): number {
  return source.slice(0, offset).split('\n').length;
}

function isRaw(text: string): boolean {
  const trimmed = text.trim();
  return trimmed !== '' && LETTER.test(trimmed) && !ALLOWED.has(trimmed);
}

type Node = { type?: string; start?: number; [key: string]: unknown };

function scan(file: string): Hit[] {
  const source = readFileSync(join(SRC, file), 'utf8');
  const ast = parse(source, { modern: true });
  const hits: Hit[] = [];
  const report = (node: Node, text: string) =>
    hits.push({ file, line: lineAt(source, node.start ?? 0), text: text.trim() });

  const walk = (value: unknown): void => {
    if (Array.isArray(value)) return value.forEach(walk);
    if (!value || typeof value !== 'object') return;
    const node = value as Node;
    if (node.type === 'Text') {
      if (isRaw(String(node.data))) report(node, String(node.data));
      return;
    }
    if (node.type === 'Attribute') {
      if (!TEXT_ATTRIBUTES.has(String(node.name)) || !Array.isArray(node.value)) return;
      for (const part of node.value as Node[]) {
        if (part.type === 'Text' && isRaw(String(part.data))) report(part, String(part.data));
      }
      return;
    }
    // Expressions are code, not markup: string literals there are keys or CSS.
    if (node.type === 'ExpressionTag' || node.type === 'StyleDirective') return;
    for (const [key, child] of Object.entries(node)) {
      if (key === 'expression' || key === 'metadata') continue;
      walk(child);
    }
  };

  walk(ast.fragment);
  return hits;
}

describe('svelte templates', () => {
  it('route every user-facing string through t()', () => {
    const hits = svelteFiles().flatMap(scan);
    const report = hits.map((h) => `${h.file}:${h.line}  "${h.text}"`);
    expect(report).toEqual([]);
  });
});
