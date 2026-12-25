import { browser } from '$app/env';
import { getUiState, setUiState } from '#lib/api/settings.js';
import { log } from '#lib/utils/log.js';
import { readStringSet, removeRaw } from '#lib/utils/storage.js';
import { parseIds } from './createIdSetState.svelte';

const DB_KEY = 'trusted_domains';
const LEGACY_KEY = 'kursal:trustedDomains';

const BUILTIN_TRUSTED = new Set<string>(['kursal.chat']);

function normalize(host: string): string {
  return host
    .trim()
    .toLowerCase()
    .replace(/^\.+|\.+$/g, '');
}

function createTrustedDomainsState() {
  let domains = $state<string[]>([]);

  async function init() {
    if (!browser) return;
    const legacy = readStringSet(LEGACY_KEY);
    try {
      const fromDb = parseIds(await getUiState(DB_KEY));
      domains = [...new Set([...fromDb, ...legacy, ...domains])].sort();
      // The list used to sit in localStorage, unencrypted.
      if (legacy.size > 0) await persist();
      removeRaw(LEGACY_KEY);
    } catch (e) {
      log.error('Failed to load trusted domains:', e);
    }
  }

  async function persist() {
    await setUiState(DB_KEY, domains.length > 0 ? JSON.stringify(domains) : '');
  }

  function commit(next: string[]) {
    domains = next;
    void persist().catch((e) => log.error('Failed to save trusted domains:', e));
  }

  function isTrusted(host: string): boolean {
    const h = normalize(host);
    if (!h) return false;
    if (BUILTIN_TRUSTED.has(h)) return true;
    return domains.includes(h);
  }

  function trust(host: string) {
    const h = normalize(host);
    if (!h || BUILTIN_TRUSTED.has(h) || domains.includes(h)) return;
    commit([...domains, h].sort());
  }

  function untrust(host: string) {
    const h = normalize(host);
    if (!domains.includes(h)) return;
    commit(domains.filter((d) => d !== h));
  }

  function clear() {
    commit([]);
  }

  return {
    init,
    get domains() {
      return domains;
    },
    get builtin() {
      return [...BUILTIN_TRUSTED];
    },
    isTrusted,
    trust,
    untrust,
    clear,
  };
}

export const trustedDomainsState = createTrustedDomainsState();
