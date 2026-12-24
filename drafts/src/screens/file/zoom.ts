import { type RefObject, useEffect, useRef, useState } from 'react';

/** How large the picture is, where 1 shows all of it, and how far its middle
 * has moved from where it rests, in pixels. */
export interface Zoom {
  s: number;
  x: number;
  y: number;
  /** Glide there. Off while a hand is moving it. */
  smooth: boolean;
}

export type Point = { x: number; y: number };

const WHOLE: Zoom = { s: 1, x: 0, y: 0, smooth: true };
const MOST = 8;

/** Keeps the picture over the window it is seen through. While it is smaller
 * than the window it drifts to the middle. */
function hold(at: number, size: number, scaled: number, from: number, room: number): number {
  const middle = room / 2 - (from + size / 2);
  if (scaled <= room) return room > size ? (middle * (scaled - size)) / (room - size) : 0;
  const most = (scaled - room) / 2;
  return Math.min(middle + most, Math.max(middle - most, at));
}

/** Zooming for a box that is seen through a window. */
export function useZoom(view: RefObject<HTMLElement | null>, box: RefObject<HTMLElement | null>) {
  const [zoom, setZoom] = useState(WHOLE);
  const now = useRef(zoom);

  const set = (to: Zoom) => {
    const [outer, inner] = [view.current, box.current];
    if (!outer || !inner) return;
    const s = Math.min(MOST, Math.max(1, to.s));
    now.current = s < 1.02 ? { ...WHOLE, smooth: to.smooth } : {
      s,
      x: hold(to.x, inner.offsetWidth, inner.offsetWidth * s, inner.offsetLeft, outer.clientWidth),
      y: hold(to.y, inner.offsetHeight, inner.offsetHeight * s, inner.offsetTop, outer.clientHeight),
      smooth: to.smooth,
    };
    setZoom(now.current);
  };
  /** From the middle of the box at rest to a point on the screen. */
  const reach = (point: Point): Point => {
    const [outer, inner] = [view.current, box.current];
    const at = outer?.getBoundingClientRect();
    if (!at || !inner) return { x: 0, y: 0 };
    return { x: point.x - at.left - inner.offsetLeft - inner.offsetWidth / 2, y: point.y - at.top - inner.offsetTop - inner.offsetHeight / 2 };
  };
  /** Zooms so that what was under one point ends up under another. */
  const carry = (base: Zoom, s: number, from: Point, to: Point, smooth = false) => {
    const [a, b] = [reach(from), reach(to)];
    const next = Math.min(MOST, Math.max(1, s));
    set({ s: next, x: b.x - ((a.x - base.x) / base.s) * next, y: b.y - ((a.y - base.y) / base.s) * next, smooth });
  };
  const middle = (): Point => {
    const at = view.current?.getBoundingClientRect();
    return at ? { x: at.left + at.width / 2, y: at.top + at.height / 2 } : { x: 0, y: 0 };
  };
  /** Moves a spot on the picture into the window, if it is outside. */
  const reveal = (spot: Point) => {
    const [outer, inner] = [view.current, box.current];
    const { s, x, y } = now.current;
    if (!outer || !inner || s === 1) return;
    const [left, top] = [(spot.x - 0.5) * inner.offsetWidth * s, (spot.y - 0.5) * inner.offsetHeight * s];
    const [cx, cy] = [inner.offsetLeft + inner.offsetWidth / 2, inner.offsetTop + inner.offsetHeight / 2];
    const seen = cx + x + left > 24 && cx + x + left < outer.clientWidth - 48 && cy + y + top > 48 && cy + y + top < outer.clientHeight - 24;
    if (!seen) set({ s, x: outer.clientWidth / 2 - cx - left, y: outer.clientHeight / 2 - cy - top, smooth: true });
  };

  useEffect(() => {
    if (!view.current) return;
    const size = new ResizeObserver(() => now.current.s > 1 && set({ ...now.current, smooth: false }));
    size.observe(view.current);
    return () => size.disconnect();
  }, []);

  return { zoom, now, set, carry, middle, reveal, whole: () => set(WHOLE) };
}
