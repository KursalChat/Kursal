import { fromAction } from 'svelte/attachments';
import { impact } from '#lib/utils/haptics.js';
import { readInsetBounds } from '#lib/utils/geometry.js';

const AXIS_LOCK = 10;
const MOVE_TOLERANCE = 8;
const VELOCITY_WINDOW_MS = 100;
const CLICK_GUARD_MS = 400;
// A tap or the start of a scroll ends well before this, so only real holds show as pressed.
const PRESS_FEEDBACK_MS = 120;

interface Sample {
  x: number;
  y: number;
  t: number;
}

// px/ms over the last few samples, so a drag that stops before release reads as still.
export function velocityTracker() {
  const samples: Sample[] = [];
  return {
    reset() {
      samples.length = 0;
    },
    add(x: number, y: number) {
      samples.push({ x, y, t: performance.now() });
      if (samples.length > 8) samples.shift();
    },
    read(): { vx: number; vy: number } {
      const now = performance.now();
      const recent = samples.filter((s) => now - s.t <= VELOCITY_WINDOW_MS);
      const first = recent[0];
      const last = recent[recent.length - 1];
      const dt = first && last ? last.t - first.t : 0;
      if (dt <= 0) return { vx: 0, vy: 0 };
      return { vx: (last.x - first.x) / dt, vy: (last.y - first.y) / dt };
    },
  };
}

export interface SwipeMove {
  dx: number;
  dy: number;
}

export interface SwipeRelease extends SwipeMove {
  vx: number;
  vy: number;
}

export interface SwipeOptions {
  axis?: 'x' | 'y';
  // Only deltas of this sign lock the gesture, so a list can still scroll the other way.
  direction?: 1 | -1;
  enabled?: boolean;
  // Start only within this many px of the left safe edge.
  edge?: number;
  canStart?: (e: TouchEvent) => boolean;
  onStart?: () => void;
  onMove: (m: SwipeMove) => void;
  onEnd: (r: SwipeRelease) => void;
}

// An edge swipe outranks every other swipe under the same finger, and the
// innermost edge swipe outranks the ones around it.
const edgeTouches = new WeakSet<Event>();
const claimedTouches = new WeakSet<Event>();

export function swipe(options: () => SwipeOptions) {
  return fromAction(swipeAction, options);
}

// Listeners stay passive so a scroll container under the gesture never waits on JS.
function swipeAction(node: HTMLElement, options: SwipeOptions) {
  let opts = options;
  let start: { x: number; y: number } | null = null;
  let locked = false;
  const velocity = velocityTracker();

  function reset() {
    start = null;
    locked = false;
    velocity.reset();
  }

  function eligible(e: TouchEvent): boolean {
    return opts.enabled !== false && e.touches.length === 1 && (!opts.canStart || opts.canStart(e));
  }

  function inEdge(e: TouchEvent): boolean {
    return opts.edge !== undefined && e.touches[0].clientX <= readInsetBounds(0).left + opts.edge;
  }

  function onTouchStartCapture(e: TouchEvent) {
    if (inEdge(e) && eligible(e)) edgeTouches.add(e);
  }

  // A drag that stops for any other reason than its own release snaps back. The
  // move comes first, so a handler that commits on distance travelled sees none.
  function abort() {
    const dragging = start && locked;
    reset();
    if (!dragging) return;
    opts.onMove({ dx: 0, dy: 0 });
    opts.onEnd({ dx: 0, dy: 0, vx: 0, vy: 0 });
  }

  function onTouchStart(e: TouchEvent) {
    abort();
    if (!eligible(e)) return;
    if (opts.edge !== undefined) {
      if (!inEdge(e) || claimedTouches.has(e)) return;
      claimedTouches.add(e);
    } else if (edgeTouches.has(e)) {
      return;
    }
    const t = e.touches[0];
    start = { x: t.clientX, y: t.clientY };
    velocity.add(t.clientX, t.clientY);
  }

  function onTouchMove(e: TouchEvent) {
    if (!start) return;
    const t = e.touches[0];
    const dx = t.clientX - start.x;
    const dy = t.clientY - start.y;
    velocity.add(t.clientX, t.clientY);
    if (!locked) {
      if (Math.abs(dx) < AXIS_LOCK && Math.abs(dy) < AXIS_LOCK) return;
      const alongX = Math.abs(dx) > Math.abs(dy);
      const main = (opts.axis ?? 'x') === 'x' ? dx : dy;
      const wrongAxis = (opts.axis ?? 'x') === 'x' ? !alongX : alongX;
      if (wrongAxis || (opts.direction && Math.sign(main) !== opts.direction)) {
        reset();
        return;
      }
      locked = true;
      opts.onStart?.();
    }
    opts.onMove({ dx, dy });
  }

  function onTouchEnd(e: TouchEvent) {
    if (!start || !locked) {
      reset();
      return;
    }
    const t = e.changedTouches[0];
    const { vx, vy } = velocity.read();
    const release = { dx: t.clientX - start.x, dy: t.clientY - start.y, vx, vy };
    reset();
    opts.onEnd(release);
  }

  node.addEventListener('touchstart', onTouchStartCapture, { capture: true, passive: true });
  node.addEventListener('touchstart', onTouchStart, { passive: true });
  node.addEventListener('touchmove', onTouchMove, { passive: true });
  node.addEventListener('touchend', onTouchEnd);
  node.addEventListener('touchcancel', abort);

  return {
    update(next: SwipeOptions) {
      opts = next;
    },
    destroy() {
      abort();
      node.removeEventListener('touchstart', onTouchStartCapture, true);
      node.removeEventListener('touchstart', onTouchStart);
      node.removeEventListener('touchmove', onTouchMove);
      node.removeEventListener('touchend', onTouchEnd);
      node.removeEventListener('touchcancel', abort);
    },
  };
}

// Drops clicks whose press began outside `node`, like the finger lifting from
// the long press that just opened it.
export function pressGuard(node: HTMLElement) {
  const mouseOnly = navigator.maxTouchPoints === 0;
  let pressed = false;
  const arm = () => (pressed = true);
  const guard = (e: MouseEvent) => {
    // detail 0 means keyboard or assistive activation, which has no press.
    if (pressed || e.detail === 0) {
      pressed = false;
      return;
    }
    e.stopPropagation();
    e.preventDefault();
  };
  node.addEventListener('touchstart', arm, { capture: true, passive: true });
  if (mouseOnly) node.addEventListener('pointerdown', arm, true);
  node.addEventListener('click', guard, true);
  return () => {
    node.removeEventListener('touchstart', arm, true);
    node.removeEventListener('pointerdown', arm, true);
    node.removeEventListener('click', guard, true);
  };
}

export interface LongPressOptions {
  ms?: number;
  enabled?: boolean;
  onPress: (at: { x: number; y: number }) => void;
}

export function longPress(options: () => LongPressOptions) {
  return fromAction(longPressAction, options);
}

function longPressAction(node: HTMLElement, options: LongPressOptions) {
  let opts = options;
  let timer: ReturnType<typeof setTimeout> | null = null;
  let feedback: ReturnType<typeof setTimeout> | null = null;
  let origin: { x: number; y: number } | null = null;
  let firedAt = -Infinity;

  function release() {
    if (feedback) clearTimeout(feedback);
    feedback = null;
    node.removeAttribute('data-pressing');
  }

  function cancel() {
    if (timer) clearTimeout(timer);
    timer = null;
    origin = null;
    release();
  }

  function onTouchStart(e: TouchEvent) {
    cancel();
    if (opts.enabled === false || e.touches.length !== 1) return;
    const t = e.touches[0];
    origin = { x: t.clientX, y: t.clientY };
    const at = origin;
    feedback = setTimeout(() => node.setAttribute('data-pressing', ''), PRESS_FEEDBACK_MS);
    timer = setTimeout(() => {
      timer = null;
      release();
      firedAt = performance.now();
      void impact('medium');
      opts.onPress(at);
    }, opts.ms ?? 450);
  }

  function onTouchMove(e: TouchEvent) {
    if (!origin) return;
    const t = e.touches[0];
    if (Math.hypot(t.clientX - origin.x, t.clientY - origin.y) > MOVE_TOLERANCE) cancel();
  }

  // The finger lifting after a long press must not also count as a tap.
  function onClickCapture(e: MouseEvent) {
    if (performance.now() - firedAt > CLICK_GUARD_MS) return;
    e.preventDefault();
    e.stopPropagation();
  }

  node.addEventListener('touchstart', onTouchStart, { passive: true });
  node.addEventListener('touchmove', onTouchMove, { passive: true });
  node.addEventListener('touchend', cancel);
  node.addEventListener('touchcancel', cancel);
  node.addEventListener('click', onClickCapture, true);

  return {
    update(next: LongPressOptions) {
      opts = next;
    },
    destroy() {
      cancel();
      node.removeEventListener('touchstart', onTouchStart);
      node.removeEventListener('touchmove', onTouchMove);
      node.removeEventListener('touchend', cancel);
      node.removeEventListener('touchcancel', cancel);
      node.removeEventListener('click', onClickCapture, true);
    },
  };
}
