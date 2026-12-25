// What an account may do in a folder and in what is in it, the way the core works it
// out. Without a screen, so it can be tested alone.

import type { Entry, Level, Limits, Share } from '@node-black/client';

const RANK: Record<Level, number> = { read: 1, write: 2, admin: 3 };

/** What an account may do at one place, and why. */
export interface Standing {
  level: Level | null;
  /** Where that comes from: this very place, or the name of one above it. */
  from: 'here' | { name: string };
  /** Folders in it stay closed. */
  onlyHere: boolean;
  until: number | null;
}

/** At a place that the account was given. */
export const standsAt = ({ level, only_here: onlyHere, until }: Share): Standing => ({ level, from: 'here', onlyHere, until });

/** At something straight inside a place. `given` is everything the account was given,
 * by ref. */
export function standsIn(one: Pick<Entry, 'ref' | 'holds_nodes' | 'limited'>, around: Standing & { name: string }, given: ReadonlyMap<string, Share>): Standing {
  const here = given.get(one.ref);
  const closed = around.level === null || (around.onlyHere && one.holds_nodes)
    // It has a list of people of its own, and only an Admin comes in from above.
    || (one.limited && around.level !== 'admin');
  const above = closed ? null : around.level;
  if (here && (above === null || RANK[here.level] >= RANK[above])) return standsAt(here);
  return { level: above, from: around.from === 'here' ? { name: around.name } : around.from, onlyHere: false, until: above === null ? null : around.until };
}

/** An AI on somebody's account has at most what that has, and never decides who gets
 * in. */
export const atMost = (level: Level | null, limits: Pick<Limits, 'level'> | undefined): Level | null => {
  if (level === null || !limits) return level;
  const least = RANK[level] < RANK[limits.level] ? level : limits.level;
  return least === 'admin' ? 'write' : least;
};
