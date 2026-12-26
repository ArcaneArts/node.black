// Crossfade between pages. A gesture that already moved the page completes
// immediately, without another transition.

import { type RefObject, useLayoutEffect, useRef } from 'react';
import { flushSync } from 'react-dom';
import { isCalm } from './width.ts';

let alreadyMoved = false;

export function travel(change: () => void, { still = false }: { still?: boolean } = {}): void {
  if (still) {
    alreadyMoved = true;
    try { flushSync(change); } finally { alreadyMoved = false; }
    return;
  }
  if (isCalm() || !document.startViewTransition) {
    change();
    return;
  }
  // Whoever goes on before it is done skips the rest of the way. The page is
  // right, so that is no error. What goes wrong in `change` still is one.
  document.startViewTransition(() => flushSync(change)).ready.catch(() => {});
}

/** Only the first set of rows enters together. Filtering and scrolling can
 * replace any of them without starting another wave. */
export function useEntrance(box: RefObject<HTMLElement | null>, ready: boolean): void {
  const entered = useRef(false);
  useLayoutEffect(() => {
    const group = box.current;
    if (!group || !ready || entered.current) return;
    entered.current = true;
    if (alreadyMoved || isCalm() || group.closest('.nb-panel, .nb-row-more')) return;
    const easing = getComputedStyle(group).getPropertyValue('--ease').trim();
    const rows = group.querySelectorAll(':scope > :is(.nb-browse-row, .nb-tile, .nb-row)');
    const wave = Array.from(rows, (row, i) => row.animate(
      [{ opacity: 0, translate: '0 10px' }, { opacity: 1, translate: '0 0' }],
      { duration: 300, delay: Math.min(190, 17 * i), easing, fill: 'backwards' },
    ));
    const focus = group.closest<HTMLElement>('[role=treegrid]') ?? group;
    const finish = () => { for (const animation of wave) animation.cancel(); };
    if (focus.matches(':focus-within')) return finish();
    focus.addEventListener('focusin', finish, { once: true });
    void Promise.allSettled(wave.map((one) => one.finished)).then(() => focus.removeEventListener('focusin', finish));
  }, [box, ready]);
}
