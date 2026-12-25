import type { onNavigate } from '$app/navigation';
import { viewport } from '#lib/state/viewport.svelte.js';

type OnNavigate = Parameters<Parameters<typeof onNavigate>[0]>[0];

type ViewTransitionDocument = Document & {
  startViewTransition?: (update: () => Promise<void>) => { finished: Promise<void> };
};

const CHAT_ROUTE = '/(app)/chat/[id]';

// Compact screens animate pages with the stack instead, which a snapshot would fight.
export function routeTransition(nav: OnNavigate): Promise<void> | void {
  const doc = document as ViewTransitionDocument;
  if (!doc.startViewTransition || viewport.compact || viewport.reducedMotion) return;
  if (!nav.to || nav.from?.url.pathname === nav.to.url.pathname) return;
  // A running transition drops :hover, which makes the clicked contact row reflow twice.
  if (nav.to.route.id === CHAT_ROUTE) return;
  const root = document.documentElement;
  return new Promise((resolve) => {
    root.dataset.vt = 'route';
    const vt = doc.startViewTransition!(async () => {
      resolve();
      await nav.complete;
    });
    void vt.finished.finally(() => {
      delete root.dataset.vt;
    });
  });
}
