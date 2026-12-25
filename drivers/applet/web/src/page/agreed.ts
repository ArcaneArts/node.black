// What somebody agreed to for an app. It is kept on this device, by person and
// app. Only the page of node.black can write there: the frame of an app has an
// origin of its own, and whoever changes the file of an app has no way in.

import type { Place } from '../kit/plan.ts';

export interface Agreed {
  places: readonly Pick<Place, 'ref' | 'may'>[];
  /** The revision of the app they looked at. */
  rev: number;
  at: number;
}

/** What this needs of `localStorage`. */
export interface Shelf {
  getItem: (key: string) => string | null;
  setItem: (key: string, value: string) => void;
  removeItem: (key: string) => void;
}

const keyOf = (me: string, app: string): string => `applet:${me}:${app}`;

export function readAgreed(shelf: Shelf, me: string, app: string): Agreed | null {
  try {
    const it = JSON.parse(shelf.getItem(keyOf(me, app)) ?? 'null') as Agreed | null;
    return it && Array.isArray(it.places) && typeof it.rev === 'number' ? it : null;
  } catch {
    return null;
  }
}
export const writeAgreed = (shelf: Shelf, me: string, app: string, agreed: Agreed): void => shelf.setItem(keyOf(me, app), JSON.stringify(agreed));
export const forgetAgreed = (shelf: Shelf, me: string, app: string): void => shelf.removeItem(keyOf(me, app));

/** Whether they agreed to all of it. Less than before is fine, and more is not.
 * Places are compared by what they are and not by their path, so a path that
 * leads somewhere else by now is a new place. */
export const covers = (agreed: Agreed | null, wanted: readonly Pick<Place, 'ref' | 'may'>[]): boolean =>
  agreed !== null && wanted.every((one) => agreed.places.some((had) => had.ref === one.ref && (had.may === 'write' || one.may === 'read')));
