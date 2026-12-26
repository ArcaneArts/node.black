// Crossfade between pages. A gesture that already moved the page completes
// immediately, without another transition.

import { flushSync } from 'react-dom';
import { arrive } from './enter.ts';
import { isCalm } from './width.ts';

/** So long the page before stays where it is, if the next one still waits for
 * something. It is nearly always there by then, and nobody sees an empty page. */
const PATIENCE = 120;

export function travel(change: () => void, { still = false }: { still?: boolean } = {}): void {
  if (still) {
    arrive(true);
    flushSync(change);
    return;
  }
  if (isCalm() || !document.startViewTransition) {
    arrive(false);
    change();
    return;
  }
  // Whoever goes on before it is done skips the rest of the way. The page is
  // right, so that is no error. What goes wrong in `change` still is one.
  document.startViewTransition(() => {
    arrive(false);
    flushSync(change);
    return isWaiting() ? there() : undefined;
  }).ready.catch(() => {});
}

const isWaiting = (): boolean => document.querySelector('.nb-main :is(.nb-loading, [aria-busy=true])') !== null;

const there = (): Promise<void> => new Promise((done) => {
  const look = new MutationObserver(() => { if (!isWaiting()) go(); });
  const late = setTimeout(() => go(), PATIENCE);
  const go = () => {
    look.disconnect();
    clearTimeout(late);
    done();
  };
  look.observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ['aria-busy'] });
});
