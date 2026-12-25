const IDLE_MS = 1200;

// A sticky header is stuck when the content after it has slid underneath.
// Measured only once scrolling settles, so a scroll frame never pays for it.
export function idleStuck(selector: string) {
  return (node: HTMLElement) => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const marked = new Set<HTMLElement>();

    function mark() {
      for (const el of node.querySelectorAll<HTMLElement>(selector)) {
        const next = el.nextElementSibling;
        if (!next || next.getBoundingClientRect().top >= el.getBoundingClientRect().bottom) {
          continue;
        }
        el.dataset.stuck = '';
        marked.add(el);
      }
    }

    function onScroll() {
      for (const el of marked) delete el.dataset.stuck;
      marked.clear();
      clearTimeout(timer);
      timer = setTimeout(mark, IDLE_MS);
    }

    node.addEventListener('scroll', onScroll, { passive: true });
    return () => {
      clearTimeout(timer);
      node.removeEventListener('scroll', onScroll);
    };
  };
}
