// Fingers on a screen that has a mouse. One moves the pointer from where it is, so it
// can be moved exactly, also where a finger would hide what is below it. A tap
// presses, holding down opens the menu, two fingers turn the wheel or pinch.

export interface FingerOptions {
  /** The pointer goes this far, in pixels of this screen. */
  move: (x: number, y: number) => void;
  /** A tap, with the place it was at. */
  tap: (button: 'left' | 'right', at: { x: number; y: number }) => void;
  /** The left button is held from now on, or is let go. */
  hold: (down: boolean) => void;
  scroll: (x: number, y: number) => void;
  pinch: (by: number, around: { x: number; y: number }) => void;
}

const HOLD = 480;
const STILL = 9;
/** Between two taps that belong together. */
const TWICE = 280;

interface Point { x: number; y: number }

export function fingers(box: HTMLElement, { move, tap, hold, scroll, pinch }: FingerOptions): () => void {
  let from: Point | undefined;
  let last: Point = { x: 0, y: 0 };
  let moved = false;
  let dragging = false;
  let many = 0;
  let apart = 0;
  let middle: Point = { x: 0, y: 0 };
  let pinching: boolean | undefined;
  let tapped = -Infinity;
  let began = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const place = (one: Touch): Point => {
    const { left, top } = box.getBoundingClientRect();
    return { x: one.clientX - left, y: one.clientY - top };
  };
  const two = (e: TouchEvent) => {
    const [a, b] = [e.touches[0], e.touches[1]].map((one) => (one ? place(one) : { x: 0, y: 0 })) as [Point, Point];
    return { apart: Math.hypot(a.x - b.x, a.y - b.y), middle: { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 } };
  };

  const down = (e: TouchEvent) => {
    e.preventDefault();
    clearTimeout(timer);
    many = Math.max(many, e.touches.length);
    if (e.touches.length === 2) {
      ({ apart, middle } = two(e));
      pinching = undefined;
      return;
    }
    const [one] = e.touches;
    if (!one || e.touches.length > 2) return;
    [from, last, moved, many, began] = [place(one), place(one), false, 1, e.timeStamp];
    // A tap and then a drag, as on a trackpad.
    dragging = e.timeStamp - tapped < TWICE;
    if (dragging) hold(true);
    else timer = setTimeout(() => { if (!moved && many === 1 && from) { tap('right', from); from = undefined; } }, HOLD);
  };
  const go = (e: TouchEvent) => {
    e.preventDefault();
    if (e.touches.length === 2) {
      const now = two(e);
      // Which of the two it is, is decided once. Both at once is neither.
      if (pinching === undefined) {
        const [wider, further] = [Math.abs(now.apart - apart), Math.hypot(now.middle.x - middle.x, now.middle.y - middle.y)];
        if (Math.max(wider, further) < STILL) return;
        pinching = wider > further;
        moved = true;
      }
      if (pinching && apart > 0) pinch(now.apart / apart, now.middle);
      else scroll(middle.x - now.middle.x, middle.y - now.middle.y);
      ({ apart, middle } = now);
      return;
    }
    const [one] = e.touches;
    if (!one || !from || many > 1) return;
    const now = place(one);
    if (!moved && Math.hypot(now.x - from.x, now.y - from.y) < STILL) return;
    if (!moved) { moved = true; last = now; clearTimeout(timer); return; }
    move(now.x - last.x, now.y - last.y);
    last = now;
  };
  const up = (e: TouchEvent) => {
    e.preventDefault();
    if (e.touches.length > 0) return;
    clearTimeout(timer);
    const quick = e.timeStamp - began < HOLD;
    if (dragging) hold(false);
    // The second tap of two has pressed already, by holding for a moment.
    if (!moved && quick && many === 2) tap('right', middle);
    else if (!moved && quick && many === 1 && from && !dragging) { tap('left', from); tapped = e.timeStamp; }
    [from, dragging, many] = [undefined, false, 0];
  };
  const options = { passive: false } as const;
  box.addEventListener('touchstart', down, options);
  box.addEventListener('touchmove', go, options);
  box.addEventListener('touchend', up, options);
  box.addEventListener('touchcancel', up, options);
  return () => {
    clearTimeout(timer);
    box.removeEventListener('touchstart', down);
    box.removeEventListener('touchmove', go);
    box.removeEventListener('touchend', up);
    box.removeEventListener('touchcancel', up);
  };
}

/** A finger that moves quickly wants to get far, and one that moves slowly exact. */
export const faster = (moved: number): number => moved * (1 + Math.min(1.8, Math.abs(moved) / 9));
