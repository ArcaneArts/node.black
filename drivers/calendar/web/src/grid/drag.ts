// Making, moving and stretching, in every view. A mouse begins as soon as it
// moves. A finger first holds still for a moment, or it could not scroll.

import { type RefObject, useCallback, useEffect, useRef, useState } from 'react';
import { DAY, type DayNumber, HOUR, MINUTE } from '../days.ts';
import type { Placed } from '../events.ts';

/** Where a pointer is: a day, and a time unless it is above the hours. */
export interface Spot {
  day: DayNumber;
  /** Minutes since midnight. */
  minute: number | null;
}

/** When something will be if it is let go now, on the clock of whoever looks. */
export interface Times {
  from: number;
  to: number;
  days: boolean;
}

export interface Held extends Times {
  kind: 'make' | 'move' | 'start' | 'end';
  one: Placed | null;
}

const STEP = 15 * MINUTE;
const snap = (at: number): number => Math.round(at / STEP) * STEP;
const clock = ({ day, minute }: Spot): number => day * DAY + (minute ?? 0) * MINUTE;

/** Where something ends up. Everything about dragging that can be wrong without
 * a mouse is in here, so it has tests of its own. */
export function drag(kind: Held['kind'], one: Placed | null, start: Spot, now: Spot): Times {
  if (kind === 'make' || !one) {
    if (start.minute === null || now.minute === null) {
      const [a, b] = [Math.min(start.day, now.day), Math.max(start.day, now.day)];
      return { from: a * DAY, to: (b + 1) * DAY, days: true };
    }
    const [a, b] = [clock(start), clock(now)].sort((x, y) => x - y) as [number, number];
    // From the line above to the line below, so the place under the pointer is
    // always in it.
    const from = Math.floor(a / STEP) * STEP;
    return { from, to: Math.max(from + STEP, Math.ceil(b / STEP) * STEP), days: false };
  }
  const long = one.to - one.from;
  if (kind === 'end' || kind === 'start') {
    const step = one.days ? DAY : STEP;
    const at = one.days ? (kind === 'end' ? (now.day + 1) * DAY : now.day * DAY) : snap(clock({ day: now.day, minute: now.minute ?? 0 }));
    return kind === 'end' ? { from: one.from, to: Math.max(one.from + step, at), days: one.days } : { from: Math.min(one.to - step, at), to: one.to, days: one.days };
  }
  const by = (now.day - start.day) * DAY;
  // Up to the whole days, or down from them.
  if (now.minute === null && start.minute !== null) return { from: now.day * DAY, to: (now.day + 1) * DAY, days: true };
  if (now.minute !== null && start.minute === null) {
    const from = snap(clock(now));
    return { from, to: from + (one.days ? HOUR : Math.min(long, DAY - STEP)), days: false };
  }
  if (now.minute === null || start.minute === null) return { from: one.from + by, to: one.to + by, days: one.days };
  const from = snap(one.from + clock(now) - clock(start));
  return { from, to: from + long, days: false };
}

interface Options {
  /** The box everything happens in. It scrolls. */
  box: RefObject<HTMLElement | null>;
  spot: (x: number, y: number) => Spot;
  find: (uid: string) => Placed | undefined;
  /** Whether empty space makes something new. */
  makes: boolean;
  onDone: (held: Held, box: DOMRect | null) => void;
  /** Pressed without moving. */
  onTap: (one: Placed | null, spot: Spot, box: DOMRect) => void;
  onMenu: (one: Placed, at: { x: number; y: number }) => void;
}

/** How long a finger holds still before it lifts something. */
const HOLD = 300;
const SLACK = { mouse: 4, touch: 9 };
/** This close to the edge the view goes along. */
const EDGE = 36;

/** Watches the pointer. Gives what is held right now. */
export function useDrag(options: Options): { held: Held | null; cancel: () => void } {
  const [held, setHeld] = useState<Held | null>(null);
  const now = useRef(options);
  now.current = options;
  const stop = useRef<(() => void) | null>(null);
  const cancel = useCallback(() => stop.current?.(), []);
  const { box } = options;

  useEffect(() => {
    const el = box.current;
    if (!el) return;

    const down = (event: PointerEvent) => {
      if (event.button !== 0 || !event.isPrimary || stop.current) return;
      const target = event.target as HTMLElement;
      if (target.closest('[data-still]')) return;
      const block = target.closest<HTMLElement>('[data-uid]');
      const one = block ? now.current.find(block.dataset.uid ?? '') ?? null : null;
      const grip = target.closest<HTMLElement>('[data-grip]')?.dataset.grip as 'start' | 'end' | undefined;
      const touch = event.pointerType === 'touch';
      const start = now.current.spot(event.clientX, event.clientY);
      const kind: Held['kind'] = one ? grip ?? 'move' : 'make';
      const may = one ? one.moves : now.current.makes;
      let last = { x: event.clientX, y: event.clientY };
      let lifted = false;
      let menu = false;
      let current: Held | null = null;
      let frame = 0;

      const put = () => {
        const next: Held = { kind, one, ...drag(kind, one, start, now.current.spot(last.x, last.y)) };
        if (current && current.from === next.from && current.to === next.to && current.days === next.days) return;
        current = next;
        setHeld(next);
      };
      const along = () => {
        const rect = el.getBoundingClientRect();
        const pull = (at: number, low: number, high: number) => (at < low + EDGE ? at - low - EDGE : at > high - EDGE ? at - high + EDGE : 0) / 3;
        const [x, y] = [pull(last.x, rect.left, rect.right), pull(last.y, rect.top, rect.bottom)];
        if (x !== 0 || y !== 0) {
          el.scrollBy(x, y);
          put();
        }
        frame = requestAnimationFrame(along);
      };
      const lift = () => {
        lifted = true;
        el.dataset.holds = kind;
        frame = requestAnimationFrame(along);
        put();
      };
      const hold = touch ? setTimeout(() => {
        // A finger that holds an event still wants its menu, and one that then
        // moves takes the event along.
        menu = one !== null;
        if (!may) return;
        navigator.vibrate?.(8);
        lift();
      }, HOLD) : undefined;

      const move = (e: PointerEvent) => {
        if (e.pointerId !== event.pointerId) return;
        const far = Math.hypot(e.clientX - event.clientX, e.clientY - event.clientY);
        last = { x: e.clientX, y: e.clientY };
        if (lifted) {
          if (far > SLACK.touch) menu = false;
          put();
        } else if (far > (touch ? SLACK.touch : SLACK.mouse)) {
          if (touch || !may) end();
          else lift();
        }
      };
      // While something is held, a finger moves it and not the page.
      const still = (e: TouchEvent) => {
        if (lifted || menu) e.preventDefault();
      };
      const up = (e: PointerEvent) => {
        if (e.pointerId !== event.pointerId) return;
        const drawn = el.querySelector('[data-held]')?.getBoundingClientRect() ?? null;
        const [was, done] = [lifted, current];
        const rect = block?.getBoundingClientRect() ?? new DOMRect(event.clientX, event.clientY, 0, 0);
        end();
        if (menu && one) now.current.onMenu(one, { x: event.clientX, y: event.clientY });
        else if (was && done && (!one || done.from !== one.from || done.to !== one.to || done.days !== one.days)) now.current.onDone(done, drawn);
        else if (!was) now.current.onTap(one, start, rect);
      };
      const key = (e: KeyboardEvent) => {
        if (e.key !== 'Escape') return;
        e.stopPropagation();
        end();
      };
      const end = () => {
        stop.current = null;
        clearTimeout(hold);
        cancelAnimationFrame(frame);
        delete el.dataset.holds;
        window.removeEventListener('pointermove', move);
        window.removeEventListener('pointerup', up);
        window.removeEventListener('pointercancel', end);
        window.removeEventListener('keydown', key, true);
        el.removeEventListener('touchmove', still);
        setHeld(null);
      };
      stop.current = end;
      window.addEventListener('pointermove', move);
      window.addEventListener('pointerup', up);
      window.addEventListener('pointercancel', end);
      window.addEventListener('keydown', key, true);
      el.addEventListener('touchmove', still, { passive: false });
    };

    const menu = (event: MouseEvent) => {
      const block = (event.target as HTMLElement).closest<HTMLElement>('[data-uid]');
      const one = block && now.current.find(block.dataset.uid ?? '');
      if (!one) return;
      event.preventDefault();
      // A held finger sends this too, and has opened the menu by itself.
      if ((event as PointerEvent).pointerType === 'touch') return;
      stop.current?.();
      now.current.onMenu(one, { x: event.clientX, y: event.clientY });
    };

    el.addEventListener('pointerdown', down);
    el.addEventListener('contextmenu', menu);
    return () => {
      stop.current?.();
      el.removeEventListener('pointerdown', down);
      el.removeEventListener('contextmenu', menu);
    };
  }, [box]);

  return { held, cancel };
}

/** Moves what has the focus with the arrow keys: Alt to move it, and with Shift
 * to stretch it. Gives the new times, or null for any other key. */
export function nudge(event: { key: string; altKey: boolean; shiftKey: boolean }, one: Placed): Times | null {
  if (!event.altKey || !one.moves) return null;
  const by = { ArrowUp: -STEP, ArrowDown: STEP, ArrowLeft: -DAY, ArrowRight: DAY }[event.key];
  if (by === undefined || one.days && Math.abs(by) < DAY) return null;
  if (!event.shiftKey) return { from: one.from + by, to: one.to + by, days: one.days };
  const to = one.to + by;
  return to > one.from ? { from: one.from, to, days: one.days } : null;
}
