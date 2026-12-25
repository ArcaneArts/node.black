// Going somewhere grows a thing out of its row, and going back shrinks it.

import type { CSSProperties } from 'react';
import { flushSync } from 'react-dom';
import { isCalm } from './width.ts';

let growing: string | null = null;

/** Marks the name of a thing, so it can move between a row and a title. */
export const grows = (id: string): CSSProperties | undefined => (growing === id ? { viewTransitionName: 'grows' } : undefined);
/** The same, for its picture. */
export const growsPicture = (id: string): CSSProperties | undefined => (growing === id ? { viewTransitionName: 'grows-picture' } : undefined);

/** For the app's router: draws the way from one address to the next. `redraw`
 * draws the old page once more, so the thing that moves is marked in it. With
 * `still` nothing moves, because a finger has done that already. */
export function travel(change: () => void, { from, redraw, still = false }: { from?: string | undefined; redraw?: () => void; still?: boolean } = {}): void {
  if (from !== undefined) growing = from;
  if (still) return flushSync(change);
  if (isCalm() || !document.startViewTransition) {
    change();
    return;
  }
  if (redraw) flushSync(redraw);
  // Whoever goes on before it is done skips the rest of the way. The page is
  // right, so that is no error. What goes wrong in `change` still is one.
  document.startViewTransition(() => flushSync(change)).ready.catch(() => {});
}
