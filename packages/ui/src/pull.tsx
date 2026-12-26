// A list on a phone that is pulled down, past its beginning, looks again.

import { RefreshCw } from 'lucide-react';
import { type RefObject, useEffect, useRef, useState } from 'react';
import { isCalm } from './width.ts';

/** How far a finger goes before letting go does something. */
const FAR = 72;
/** It gives way less the further it is pulled. */
const give = (by: number): number => 108 * (1 - Math.exp(-by / 130));
/** So short a look that nobody sees it does not look like one. */
const LEAST = 500;

/** Pulls `scroller` down, also by the bar over it. `does` is left out where there is
 * nothing to look for again. Draw what it returns at the top of the parent of the
 * scroller. */
export function usePull(scroller: RefObject<HTMLElement | null>, bar: RefObject<HTMLElement | null>, does: (() => Promise<unknown> | void) | undefined) {
  const [state, setState] = useState<'still' | 'near' | 'far' | 'busy'>('still');
  const mark = useRef<HTMLDivElement>(null);
  const now = useRef(does);
  now.current = does;
  const can = does !== undefined;
  useEffect(() => {
    const box = scroller.current;
    if (!box || !can) return;
    let from: { x: number; y: number } | null = null;
    let by = 0;
    let busy = false;
    const draw = (to: number, slowly: boolean) => {
      by = to;
      const moves = [...box.children].filter((one): one is HTMLElement => one instanceof HTMLElement);
      const how = slowly && !isCalm() ? 'translate 260ms var(--ease)' : 'none';
      for (const one of moves) {
        one.style.transition = to === 0 && !slowly ? '' : how;
        one.style.translate = to === 0 ? '' : `0 ${to}px`;
      }
      if (mark.current) {
        mark.current.style.opacity = String(Math.min(1, to / 40));
        mark.current.style.rotate = `${to * 3}deg`;
      }
    };
    const start = (e: TouchEvent) => {
      const [touch, more] = e.touches;
      // What moves by itself in the page, such as the days of a calendar, is not
      // the page.
      const other = e.target instanceof Element && e.target.closest('.nb-canvas, input, textarea, [role=slider]');
      from = touch && !more && !busy && !other && box.scrollTop <= 0 ? { x: touch.clientX, y: touch.clientY } : null;
    };
    const move = (e: TouchEvent) => {
      const [touch] = e.touches;
      if (!from || !touch) return;
      const down = touch.clientY - from.y;
      if (by === 0) {
        // Up scrolls, and aside belongs to the row.
        if (down < 0 || Math.abs(touch.clientX - from.x) > Math.max(8, down)) { from = null; return; }
        if (down < 8) return;
      }
      if (e.cancelable) e.preventDefault();
      draw(Math.max(0.01, give(down - 8)), false);
      const far = down - 8 > FAR;
      setState((was) => {
        if (far && was === 'near') navigator.vibrate?.(6);
        return far ? 'far' : 'near';
      });
    };
    const end = (done: boolean) => {
      if (!from) return;
      from = null;
      if (by === 0) return;
      if (!done || by < give(FAR)) {
        draw(0, true);
        setState('still');
        return;
      }
      busy = true;
      draw(44, true);
      setState('busy');
      const least = new Promise((go) => { setTimeout(go, LEAST); });
      void Promise.allSettled([Promise.resolve(now.current?.()), least]).then(() => {
        busy = false;
        draw(0, true);
        setState('still');
      });
    };
    const lift = () => end(true);
    const gone = () => end(false);
    const both = [box, bar.current].filter((one) => one !== null);
    box.toggleAttribute('data-pulls', true);
    for (const one of both) {
      one.addEventListener('touchstart', start, { passive: true });
      one.addEventListener('touchmove', move, { passive: false });
      one.addEventListener('touchend', lift);
      one.addEventListener('touchcancel', gone);
    }
    return () => {
      box.removeAttribute('data-pulls');
      for (const one of both) {
        one.removeEventListener('touchstart', start);
        one.removeEventListener('touchmove', move);
        one.removeEventListener('touchend', lift);
        one.removeEventListener('touchcancel', gone);
      }
      draw(0, false);
    };
  }, [scroller, bar, can]);
  return can ? (
    <div className="nb-pull" data-state={state} role="status">
      <div ref={mark}><RefreshCw size={18} aria-hidden /></div>
      {state === 'busy' && <span className="nb-hidden">Looking again</span>}
    </div>
  ) : null;
}

/** Pages that lie beside each other, such as the days of a calendar. */
export interface Aside {
  before: () => void;
  after: () => void;
}
/** How far a finger goes aside, in part of the width. */
const ASIDE = 0.22;

/** A finger that goes sideways over the page goes to the one before or after it.
 * What moves by itself in the page keeps its own ways, and the left edge belongs
 * to the phone. */
export function useAside(scroller: RefObject<HTMLElement | null>, bar: RefObject<HTMLElement | null>, ways: Aside | undefined): void {
  const now = useRef(ways);
  now.current = ways;
  const can = ways !== undefined;
  useEffect(() => {
    const box = scroller.current;
    if (!box || !can) return;
    let from: { x: number; y: number; at: number } | null = null;
    const start = (e: TouchEvent) => {
      const [touch, more] = e.touches;
      const other = e.target instanceof Element && e.target.closest('.nb-canvas, input, textarea');
      from = touch && !more && !other && touch.clientX >= 24 ? { x: touch.clientX, y: touch.clientY, at: e.timeStamp } : null;
    };
    const move = (e: TouchEvent) => {
      const [touch] = e.touches;
      // Whoever scrolls does not go to another day by a shaky thumb.
      if (from && touch && Math.abs(touch.clientY - from.y) > 40) from = null;
    };
    const end = (e: TouchEvent) => {
      const [touch] = e.changedTouches;
      if (!from || !touch) return;
      const by = touch.clientX - from.x;
      const quick = Math.abs(by) / Math.max(1, e.timeStamp - from.at) > 0.5 && Math.abs(by) > 40;
      if (quick || Math.abs(by) > box.clientWidth * ASIDE) now.current?.[by < 0 ? 'after' : 'before']();
      from = null;
    };
    const gone = () => { from = null; };
    const both = [box, bar.current].filter((one) => one !== null);
    for (const one of both) {
      one.addEventListener('touchstart', start, { passive: true });
      one.addEventListener('touchmove', move, { passive: true });
      one.addEventListener('touchend', end);
      one.addEventListener('touchcancel', gone);
    }
    return () => {
      for (const one of both) {
        one.removeEventListener('touchstart', start);
        one.removeEventListener('touchmove', move);
        one.removeEventListener('touchend', end);
        one.removeEventListener('touchcancel', gone);
      }
    };
  }, [scroller, bar, can]);
}
