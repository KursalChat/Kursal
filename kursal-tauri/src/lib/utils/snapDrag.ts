import { clamp, readInsetBounds, type ViewportBounds } from '#lib/utils/geometry.js';
import { select } from '#lib/utils/haptics.js';
import { readJson, writeJson } from '#lib/utils/storage.js';

export interface SnapPoint {
  x: number;
  y: number;
}

export interface SnapDragOptions {
  storageKey: string;
  fallback: SnapPoint;
  within: 'viewport' | 'parent';
  margin: number;
  stopsX?: readonly number[];
  stopsY?: readonly number[];
}

interface Area {
  left: number;
  top: number;
  width: number;
  height: number;
}

interface Sample {
  x: number;
  y: number;
  t: number;
}

interface Drag {
  id: number;
  startX: number;
  startY: number;
  originX: number;
  originY: number;
  area: Area | null;
  samples: Sample[];
}

const DRAG_THRESHOLD = 6;
const VELOCITY_WINDOW_MS = 100;
const THROW_MS = 160;
const CLICK_GUARD_MS = 400;

function nearest(value: number, stops?: readonly number[]): number {
  const v = clamp(value, 0, 1);
  if (!stops?.length) return v;
  return stops.reduce((best, s) => (Math.abs(s - v) < Math.abs(best - v) ? s : best));
}

function stored(key: string, fallback: SnapPoint): SnapPoint {
  const p = readJson<Partial<SnapPoint> | null>(key, null);
  if (!p || !Number.isFinite(p.x) || !Number.isFinite(p.y)) return fallback;
  return { x: clamp(p.x as number, 0, 1), y: clamp(p.y as number, 0, 1) };
}

export function snapDrag(node: HTMLElement, opts: SnapDragOptions) {
  let anchor = stored(opts.storageKey, opts.fallback);
  let x = 0;
  let y = 0;
  let drag: Drag | null = null;
  let draggedAt = -Infinity;

  function area(): Area {
    let b: ViewportBounds;
    if (opts.within === 'viewport') {
      b = readInsetBounds(opts.margin);
    } else {
      const parent = node.parentElement;
      b = {
        left: opts.margin,
        top: opts.margin,
        right: (parent?.clientWidth ?? 0) - opts.margin,
        bottom: (parent?.clientHeight ?? 0) - opts.margin,
      };
    }
    return {
      left: b.left,
      top: b.top,
      width: Math.max(0, b.right - b.left - node.offsetWidth),
      height: Math.max(0, b.bottom - b.top - node.offsetHeight),
    };
  }

  function moveTo(nx: number, ny: number) {
    x = nx;
    y = ny;
    node.style.translate = `${nx}px ${ny}px`;
  }

  function settle(a: Area) {
    moveTo(a.left + anchor.x * a.width, a.top + anchor.y * a.height);
  }

  function jump() {
    if (drag?.area) return;
    node.style.transition = 'none';
    settle(area());
    void node.offsetWidth;
    node.style.transition = '';
  }

  function stopListening() {
    window.removeEventListener('pointermove', onPointerMove);
    window.removeEventListener('pointerup', onPointerUp);
    window.removeEventListener('pointercancel', onPointerUp);
  }

  function onPointerDown(e: PointerEvent) {
    if (drag || !e.isPrimary || e.button !== 0) return;
    drag = {
      id: e.pointerId,
      startX: e.clientX,
      startY: e.clientY,
      originX: x,
      originY: y,
      area: null,
      samples: [],
    };
    window.addEventListener('pointermove', onPointerMove);
    window.addEventListener('pointerup', onPointerUp);
    window.addEventListener('pointercancel', onPointerUp);
  }

  function onPointerMove(e: PointerEvent) {
    if (!drag || e.pointerId !== drag.id) return;
    const dx = e.clientX - drag.startX;
    const dy = e.clientY - drag.startY;
    if (!drag.area) {
      if (Math.hypot(dx, dy) < DRAG_THRESHOLD) return;
      drag.area = area();
      node.style.transition = 'none';
      node.toggleAttribute('data-dragging', true);
      try {
        node.setPointerCapture(e.pointerId);
      } catch {}
    }
    const a = drag.area;
    moveTo(
      clamp(drag.originX + dx, a.left, a.left + a.width),
      clamp(drag.originY + dy, a.top, a.top + a.height)
    );
    drag.samples.push({ x, y, t: performance.now() });
    if (drag.samples.length > 8) drag.samples.shift();
  }

  function onPointerUp(e: PointerEvent) {
    if (!drag || e.pointerId !== drag.id) return;
    const { area: a, samples } = drag;
    drag = null;
    stopListening();
    if (!a) return;

    const now = performance.now();
    draggedAt = now;
    node.style.transition = '';
    node.removeAttribute('data-dragging');

    const recent = samples.filter((s) => now - s.t <= VELOCITY_WINDOW_MS);
    const first = recent[0];
    const last = recent[recent.length - 1];
    const dt = first && last ? last.t - first.t : 0;
    const vx = dt > 0 ? (last.x - first.x) / dt : 0;
    const vy = dt > 0 ? (last.y - first.y) / dt : 0;

    anchor = {
      x: a.width > 0 ? nearest((x + vx * THROW_MS - a.left) / a.width, opts.stopsX) : anchor.x,
      y: a.height > 0 ? nearest((y + vy * THROW_MS - a.top) / a.height, opts.stopsY) : anchor.y,
    };
    settle(a);
    writeJson(opts.storageKey, anchor);
    void select();
  }

  function onClickCapture(e: MouseEvent) {
    if (performance.now() - draggedAt > CLICK_GUARD_MS) return;
    e.preventDefault();
    e.stopPropagation();
  }

  function onTouchStart(e: TouchEvent) {
    e.stopPropagation();
  }

  function onDragStart(e: DragEvent) {
    e.preventDefault();
  }

  node.style.touchAction = 'none';
  jump();

  const observer = new ResizeObserver(jump);
  observer.observe(node);
  if (opts.within === 'parent' && node.parentElement) observer.observe(node.parentElement);
  window.addEventListener('resize', jump);
  node.addEventListener('pointerdown', onPointerDown);
  node.addEventListener('click', onClickCapture, true);
  node.addEventListener('touchstart', onTouchStart, { passive: true });
  node.addEventListener('dragstart', onDragStart);

  return {
    destroy() {
      stopListening();
      observer.disconnect();
      window.removeEventListener('resize', jump);
      node.removeEventListener('pointerdown', onPointerDown);
      node.removeEventListener('click', onClickCapture, true);
      node.removeEventListener('touchstart', onTouchStart);
      node.removeEventListener('dragstart', onDragStart);
    },
  };
}
