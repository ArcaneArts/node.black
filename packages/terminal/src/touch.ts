// A finger on a terminal: it scrolls, two of them change the size of the letters, and
// holding it down gives the text to choose from. A tap is left to the browser, which
// makes a click of it and opens the keyboard.

export interface TouchOptions {
  /** How high a line is, in pixels. */
  line: () => number;
  /** Goes so many lines down, or up. The place is where the finger is. */
  scroll: (lines: number, at: { x: number; y: number }) => void;
  /** The letters get this much larger, compared to when the fingers came down. */
  zoom: (by: number, done: boolean) => void;
  hold: () => void;
}

const HOLD = 550;
/** A finger is never quite still. */
const STILL = 8;
/** How fast a throw gets slower, for each millisecond. */
const SLOWER = 0.996;

export function touches(box: HTMLElement, { line, scroll, zoom, hold }: TouchOptions): () => void {
  let from: { x: number; y: number } | undefined;
  let moved = false;
  let [last, when, speed, rest] = [0, 0, 0, 0];
  let apart = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let frame = 0;

  const by = (pixels: number, at: { x: number; y: number }) => {
    rest += pixels / line();
    const lines = Math.trunc(rest);
    if (lines === 0) return;
    rest -= lines;
    scroll(lines, at);
  };
  const distance = ({ touches: [one, two] }: TouchEvent) => (one && two ? Math.hypot(one.clientX - two.clientX, one.clientY - two.clientY) : 0);
  // What draws the terminal has ideas of its own about fingers.
  const mine = (e: Event) => e.stopPropagation();

  const down = (e: TouchEvent) => {
    mine(e);
    cancelAnimationFrame(frame);
    clearTimeout(timer);
    apart = 0;
    if (e.touches.length === 2) {
      apart = distance(e);
      moved = true;
      return;
    }
    const [one] = e.touches;
    if (e.touches.length !== 1 || !one) return;
    from = { x: one.clientX, y: one.clientY };
    [moved, last, when, speed, rest] = [false, one.clientY, e.timeStamp, 0, 0];
    timer = setTimeout(() => { if (!moved) { from = undefined; hold(); } }, HOLD);
  };
  const move = (e: TouchEvent) => {
    mine(e);
    if (apart > 0 && e.touches.length === 2) {
      e.preventDefault();
      return zoom(distance(e) / apart, false);
    }
    const [one] = e.touches;
    if (!from || !one) return;
    if (!moved && Math.hypot(one.clientX - from.x, one.clientY - from.y) < STILL) return;
    if (!moved) [moved, last] = [true, one.clientY];
    clearTimeout(timer);
    if (e.cancelable) e.preventDefault();
    const step = last - one.clientY;
    const took = Math.max(1, e.timeStamp - when);
    speed = speed * 0.4 + (step / took) * 0.6;
    [last, when] = [one.clientY, e.timeStamp];
    by(step, from);
  };
  const up = (e: TouchEvent) => {
    mine(e);
    clearTimeout(timer);
    if (apart > 0) {
      zoom(1, true);
      apart = 0;
      from = undefined;
      return;
    }
    if (!from || !moved) return;
    // No click, or the keyboard would open after each scroll.
    if (e.cancelable) e.preventDefault();
    const at = from;
    from = undefined;
    if (e.timeStamp - when > 60 || matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    let before = performance.now();
    const glide = (now: number) => {
      const took = now - before;
      before = now;
      by(speed * took, at);
      speed *= SLOWER ** took;
      if (Math.abs(speed) > 0.05) frame = requestAnimationFrame(glide);
    };
    frame = requestAnimationFrame(glide);
  };
  const options = { capture: true, passive: false } as const;
  box.addEventListener('touchstart', down, options);
  box.addEventListener('touchmove', move, options);
  box.addEventListener('touchend', up, options);
  box.addEventListener('touchcancel', up, options);
  return () => {
    clearTimeout(timer);
    cancelAnimationFrame(frame);
    box.removeEventListener('touchstart', down, options);
    box.removeEventListener('touchmove', move, options);
    box.removeEventListener('touchend', up, options);
    box.removeEventListener('touchcancel', up, options);
  };
}
