// A grid that scrolls on without an end, and stops at whole days or weeks.

import { type RefObject, useCallback, useEffect, useLayoutEffect, useRef } from 'react';
import type { DayNumber } from '../days.ts';

/** Nothing moved for this long, so it has stopped, or the computer is busy. */
const QUIET = 140;
/** For this long after it arrived, a browser may still move it: a glide from
 * before goes on in another thread, and does not know that it was called off. */
const ECHO = 700;

/** Goes to `day` when it changes, and says where somebody stopped. Give the
 * result to the element that scrolls. */
export function useStops({ box, along, size, days, base, day, near, onDay, onFirst }: {
  box: RefObject<HTMLElement | null>;
  along: 'left' | 'top';
  /** How many pixels one step is, or 0 while that is not known. */
  size: number;
  /** How many days one step is. */
  days: number;
  /** The day at the very beginning. */
  base: DayNumber;
  day: DayNumber;
  /** Up to how many days away it glides there. */
  near: number;
  onDay: (day: DayNumber) => void;
  /** The first step in sight, at least in part. */
  onFirst: (day: DayNumber) => void;
}): { onScroll: () => void; onWheel: () => void; onPointerDown: () => void; onTouchStart: () => void } {
  const wanted = useRef(day);
  /** It scrolls by itself and is not there yet. */
  const going = useRef(false);
  const last = useRef(-1);
  /** Until then, only a hand takes it somewhere else. */
  const rests = useRef(0);
  const quiet = useRef<ReturnType<typeof setTimeout>>(undefined);
  /** What looks where it stopped. Always the newest, since the size of a step
   * can change while this waits, and the old one would find another year. */
  const looks = useRef<() => void>(undefined);
  const lookSoon = useCallback(() => {
    clearTimeout(quiet.current);
    quiet.current = setTimeout(() => looks.current?.(), QUIET);
  }, []);
  const at = useCallback((el: HTMLElement) => (along === 'left' ? el.scrollLeft : el.scrollTop), [along]);
  const put = useCallback((el: HTMLElement, to: number, behavior: ScrollBehavior) => el.scrollTo({ [along]: to, behavior }), [along]);
  const spot = useCallback((el: HTMLElement, on: DayNumber) => {
    const most = along === 'left' ? el.scrollWidth - el.clientWidth : el.scrollHeight - el.clientHeight;
    return Math.min(most, Math.max(0, ((on - base) / days) * size));
  }, [along, base, days, size]);

  // The same day stays in sight when the size changes.
  useLayoutEffect(() => {
    if (box.current && size > 0) put(box.current, spot(box.current, wanted.current), 'instant');
  }, [box, size, put, spot]);

  const settle = useCallback(() => {
    const el = box.current;
    if (!el || size === 0 || el.dataset.holds) return;
    if (going.current) {
      const to = spot(el, wanted.current);
      if (Math.abs(at(el) - to) <= 1) {
        going.current = false;
        rests.current = performance.now() + ECHO;
        return;
      }
      // Halfway is nobody's choice. A browser may still be on its way after a
      // jump and go too far, so this looks again until it is there.
      if (at(el) === last.current) put(el, to, 'instant');
      last.current = at(el);
      lookSoon();
      return;
    }
    const nearest = Math.round(at(el) / size) * days + base;
    if (nearest !== wanted.current && performance.now() < rests.current) {
      going.current = true;
      put(el, spot(el, wanted.current), 'instant');
      lookSoon();
      return;
    }
    const to = spot(el, nearest);
    if (Math.abs(at(el) - to) > 1) put(el, to, 'smooth');
    if (nearest === wanted.current) return;
    wanted.current = nearest;
    onDay(nearest);
  }, [box, size, days, base, at, put, spot, onDay, lookSoon]);
  useLayoutEffect(() => {
    looks.current = settle;
  }, [settle]);

  // Asked to go somewhere else.
  useEffect(() => {
    const el = box.current;
    if (!el || size === 0 || day === wanted.current) return;
    const glides = Math.abs(day - wanted.current) <= near && !matchMedia('(prefers-reduced-motion: reduce)').matches;
    wanted.current = day;
    going.current = true;
    last.current = -1;
    put(el, spot(el, day), glides ? 'smooth' : 'instant');
    lookSoon();
  }, [box, day, size, near, put, spot, lookSoon]);
  useEffect(() => () => clearTimeout(quiet.current), []);

  const onScroll = useCallback(() => {
    const el = box.current;
    if (!el || size === 0) return;
    onFirst(Math.floor(at(el) / size + 0.001) * days + base);
    lookSoon();
  }, [box, size, days, base, at, onFirst, lookSoon]);
  /** Whoever scrolls by hand decides where it goes. */
  const byHand = useCallback(() => {
    going.current = false;
    rests.current = 0;
  }, []);
  return { onScroll, onWheel: byHand, onPointerDown: byHand, onTouchStart: byHand };
}
