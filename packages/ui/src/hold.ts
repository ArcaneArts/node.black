// Keeps a long conversation still while messages come and go on both sides.

import { Component, type RefObject, useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { shiftOf } from './enter.ts';
import { scrollerOf } from './lines.ts';
import { isCalm } from './width.ts';

interface Options {
  /** The IDs of the messages, in order. */
  ids: readonly string[];
  on: boolean;
  start: string | undefined;
  newFrom: string | undefined;
  onOlder: (() => void) | undefined;
  onNewer: (() => void) | undefined;
  onEnd: (() => void) | undefined;
  onRead: ((id: string) => void) | undefined;
}

/** Calls `note` right before the page changes, which a hook cannot do. */
export class Before extends Component<{ note: () => void }> {
  override getSnapshotBeforeUpdate(): null {
    this.props.note();
    return null;
  }
  override componentDidUpdate(): void {}
  override render(): null {
    return null;
  }
}

/** This close to the end counts as being there. */
const NEAR = 60;
/** What somebody scrolls with. */
const HAND = ['wheel', 'touchmove', 'pointerdown', 'keydown'] as const;
/** This close to either side, more is asked for. */
const SOON = 600;

export function useHeld({ ids, on, start, newFrom, ...given }: Options): { box: RefObject<HTMLDivElement | null>; note: () => void; away: boolean; marked: string | null; goTo: (id: string) => void; goToEnd: () => void } {
  const box = useRef<HTMLDivElement>(null);
  const now = useRef({ ids, ...given });
  now.current = { ids, ...given };
  /** Whether there was more below what is on the page, before it changes. */
  const more = useRef(given.onNewer !== undefined);
  /** Every message in sight and how far it is from the top, to hold on to. */
  const seen = useRef<{ id: string; top: number }[]>([]);
  /** How far it was scrolled then, and how much there was. */
  const scrolled = useRef(0);
  const tall = useRef(0);
  /** Follows the end, because that is where somebody is reading. */
  const follows = useRef(true);
  /** Whether somebody did something since they were last at the very end, that can
   * scroll. */
  const hand = useRef(false);
  /** Where to go once it is there. */
  const wish = useRef<{ to: string; block: 'middle' | 'upper'; mark: boolean } | 'end' | null>(start ? { to: start, block: 'middle', mark: true } : newFrom ? { to: newFrom, block: 'upper', mark: false } : 'end');
  const asked = useRef<{ older: string | undefined; newer: string | undefined }>({ older: undefined, newer: undefined });
  const readId = useRef<string | undefined>(undefined);
  const telling = useRef<ReturnType<typeof setTimeout>>(undefined);
  const [away, setAway] = useState(false);
  const [marked, setMarked] = useState<string | null>(null);

  const elementOf = (id: string) => box.current?.querySelector<HTMLElement>(`[data-message="${CSS.escape(id)}"]`) ?? null;

  /** Writes down what is in sight and where, and gives the last message that
   * can be read whole. */
  const note = useCallback((): string | undefined => {
    const outer = scrollerOf(box.current);
    if (!outer || !box.current) return undefined;
    const { top, bottom } = outer.getBoundingClientRect();
    const next: { id: string; top: number }[] = [];
    let lastWhole: string | undefined;
    for (const el of box.current.querySelectorAll<HTMLElement>('[data-message]')) {
      const spot = el.getBoundingClientRect();
      if (spot.bottom <= top) continue;
      if (spot.top >= bottom) break;
      const id = el.dataset.message ?? '';
      next.push({ id, top: spot.top - shiftOf(el) - top });
      if (spot.bottom <= bottom + 4 || spot.top <= top) lastWhole = id;
    }
    seen.current = next;
    // Whoever is at the end leaves it by scrolling. If it only grew, such as by a
    // picture that arrived, they are still there and it goes along. It may have been
    // shorter in between, such as with another font, and then the browser moved it,
    // which looks like scrolling. Safari goes all the way up for that.
    const up = scrolled.current - outer.scrollTop;
    const stays = follows.current && (up === 0 || (outer.scrollHeight !== tall.current && up > 0 && (!hand.current || up < NEAR)));
    scrolled.current = outer.scrollTop;
    tall.current = outer.scrollHeight;
    const left = outer.scrollHeight - outer.scrollTop - outer.clientHeight;
    follows.current = (stays || left < NEAR) && !more.current;
    if (left < 2) hand.current = false;
    return lastWhole;
  }, []);

  /** The same, and asks for more where it runs out. */
  const look = useCallback(() => {
    const outer = scrollerOf(box.current);
    if (!outer) return;
    const { ids: all, onOlder, onNewer, onRead } = now.current;
    more.current = onNewer !== undefined;
    const lastWhole = note();
    const left = outer.scrollHeight - outer.scrollTop - outer.clientHeight;
    setAway(left > Math.max(400, outer.clientHeight * 0.6) || onNewer !== undefined);
    // Once for each side as it is now, however often it scrolls.
    if (onOlder && outer.scrollTop < SOON && asked.current.older !== all[0]) {
      asked.current.older = all[0];
      onOlder();
    }
    if (onNewer && left < SOON && asked.current.newer !== all.at(-1)) {
      asked.current.newer = all.at(-1);
      onNewer();
    }
    if (!onRead || lastWhole === undefined) return;
    const at = all.indexOf(lastWhole);
    // Dropping some at the front moves the numbers, so the last one is found
    // again by its ID.
    const had = readId.current === undefined ? -1 : all.indexOf(readId.current);
    if (at <= had) return;
    clearTimeout(telling.current);
    telling.current = setTimeout(() => {
      if (document.visibilityState !== 'visible' || !document.hasFocus()) return;
      readId.current = lastWhole;
      now.current.onRead?.(lastWhole);
    }, 500);
  }, []);

  const mark = (id: string) => {
    setMarked(id);
    setTimeout(() => setMarked((was) => (was === id ? null : was)), 2400);
  };

  /** Puts things where they belong after the messages, or their heights, have
   * changed. It runs before anything is painted. */
  const settle = useCallback(() => {
    const outer = scrollerOf(box.current);
    if (!outer) return;
    const { onNewer } = now.current;
    const to = wish.current;
    if (to === 'end' && !onNewer) {
      wish.current = null;
      outer.scrollTop = outer.scrollHeight;
    } else if (to !== null && to !== 'end') {
      const el = elementOf(to.to);
      if (el) {
        wish.current = null;
        follows.current = false;
        const edge = outer.getBoundingClientRect();
        const spot = el.getBoundingClientRect();
        const room = to.block === 'middle' ? Math.max(0, (edge.height - spot.height) / 2) : edge.height * 0.3;
        outer.scrollTop += spot.top - edge.top - room;
        if (to.mark) mark(to.to);
      }
    } else if (follows.current && !onNewer) {
      outer.scrollTop = outer.scrollHeight;
    } else {
      const { top } = outer.getBoundingClientRect();
      // Somebody may have scrolled since, and the event for it is still to come.
      // At the very end it can also be the browser, because less is there now. That
      // only ever goes up.
      const isEnd = outer.scrollTop >= outer.scrollHeight - outer.clientHeight - 1;
      const by = outer.scrollTop - scrolled.current;
      const since = isEnd && by < 0 ? 0 : by;
      for (const one of seen.current) {
        const el = elementOf(one.id);
        if (!el) continue;
        const moved = el.getBoundingClientRect().top - shiftOf(el) - top - (one.top - since);
        if (Math.abs(moved) >= 0.5) outer.scrollTop += moved;
        break;
      }
    }
    look();
  }, [look]);

  useLayoutEffect(() => {
    if (on) settle();
  }, [on, ids, settle]);

  useEffect(() => {
    const outer = scrollerOf(box.current);
    if (!on || !outer || !box.current) return;
    const size = new ResizeObserver(settle);
    size.observe(outer);
    size.observe(box.current);
    outer.addEventListener('scroll', look, { passive: true });
    const moves = () => { hand.current = true; };
    for (const one of HAND) outer.addEventListener(one, moves, { passive: true, capture: true });
    addEventListener('focus', look);
    document.addEventListener('visibilitychange', look);
    return () => {
      size.disconnect();
      outer.removeEventListener('scroll', look);
      for (const one of HAND) outer.removeEventListener(one, moves, { capture: true });
      removeEventListener('focus', look);
      document.removeEventListener('visibilitychange', look);
      clearTimeout(telling.current);
    };
  }, [on, look, settle]);

  const goTo = useCallback((id: string) => {
    const el = elementOf(id);
    follows.current = false;
    if (!el) {
      wish.current = { to: id, block: 'middle', mark: true };
      return;
    }
    el.scrollIntoView({ block: 'center', behavior: isCalm() ? 'auto' : 'smooth' });
    mark(id);
  }, []);
  const goToEnd = useCallback(() => {
    const outer = scrollerOf(box.current);
    if (now.current.onNewer) {
      wish.current = 'end';
      now.current.onEnd?.();
      return;
    }
    follows.current = true;
    outer?.scrollTo({ top: outer.scrollHeight, behavior: isCalm() ? 'auto' : 'smooth' });
  }, []);
  return { box, note, away, marked, goTo, goToEnd };
}
