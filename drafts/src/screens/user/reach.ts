// What someone, or an AI acting as them, can reach. The map, the sentences and
// the folder picker all read this.

import { user } from '../../data/people.ts';
import type { Item, Level } from '../../data/types.ts';
import { above, get, inside, isLimited, opensAsFolder, pathOf, sharesOn } from '../../shared/store.ts';

/** One folder on the map. */
export interface Spot {
  id: string;
  label: string;
  children: Spot[];
  /** Its contents are not for whoever is looking. */
  shut?: true;
  /** Limited to its own list, and the account is not on it. */
  closed?: true;
}

const folders = (id: string): Item[] =>
  id === 'archive' ? [] : inside(id).filter(opensAsFolder).toSorted((a, b) => Number(a.closed ?? false) - Number(b.closed ?? false) || a.name.localeCompare(b.name));

const DEEPEST = 3;

function spot(item: Item, depth: number): Spot {
  const own = folders(item.id);
  return {
    id: item.id, label: item.name,
    // A folder with a single folder in it says nothing more by being split.
    children: depth < DEEPEST && own.length > 1 ? own.map((one) => spot(one, depth + 1)) : [],
  };
}

/** The organization as one person sees it: their own folder first, because it
 * is the most private, then everything they share with others. */
export function mapOf(who: string, viewer: string, bare = false): Spot {
  const { name, is } = user(who);
  const mine = spot(get(`u-${who}`), 1);
  const open = who === viewer || (is === 'avatar' && levelOf(viewer, mine.id) === 'admin');
  mine.label = who === viewer ? 'Your own folder' : `${name}'s own folder`;
  if (bare) mine.children = [];
  if (!open) Object.assign(mine, { shut: true, children: [] });
  const all = { id: 'root', label: get('root').name, children: [mine, ...folders('root').filter((one) => one.id !== 'users').map((one) => spot(one, 1))] };
  for (const one of flat(all)) if (isLimited(one.id) && !levelOf(who, one.id)) one.closed = true;
  return all;
}

export const flat = (at: Spot): Spot[] => [at, ...at.children.flatMap(flat)];
export const leaves = (at: Spot): number => (at.children.length === 0 ? 1 : at.children.reduce((sum, one) => sum + leaves(one), 0));

const RANK: Record<Level, number> = { read: 0, write: 1, admin: 2 };

/** What an account may do in a folder. Personal folders do not inherit. */
export function levelOf(who: string, id: string): Level | null {
  const path = above(id);
  const personal = path.find((one) => one.parent === 'users');
  if (personal?.id === `u-${who}`) return 'admin';
  return sharesOn(id).find((one) => one.who === who)?.level ?? null;
}

export const covers = (reach: string[], id: string): boolean => above(id).some((one) => reach.includes(one.id));

/** An AI on someone's account has at most what they have, and never Admin. */
export function through(who: string, reach: string[], most: Level, id: string): Level | null {
  const own = levelOf(who, id);
  if (!own || !covers(reach, id)) return null;
  const least = RANK[own] < RANK[most] ? own : most;
  return least === 'admin' ? 'write' : least;
}

/** Closes one folder. There are no "deny" rules, so what is left is spelled
 * out: everything beside it, all the way up. */
export function without(reach: string[], id: string, map: Spot): string[] {
  const keep = reach.filter((one) => !above(one).some((up) => up.id === id));
  const from = above(id).findLast((one) => keep.includes(one.id));
  if (!from) return keep;
  const out = keep.filter((one) => one !== from.id);
  const walk = (at: Spot) => {
    for (const child of at.children) {
      if (child.id === id || child.closed) continue;
      if (flat(child).some((one) => one.id === id)) walk(child);
      else out.push(child.id);
    }
  };
  const start = flat(map).find((one) => one.id === from.id);
  if (start) walk(start);
  return out;
}

export function withIt(reach: string[], id: string): string[] {
  return [...reach.filter((one) => !above(one).some((up) => up.id === id)), id];
}

/** The fewest folders that still hold everything it opened. */
export function used(opened: Record<string, number>): string[] {
  const all = Object.keys(opened).filter((id) => (opened[id] ?? 0) > 0);
  return all.filter((id) => !above(id).some((up) => up.id !== id && all.includes(up.id)));
}

export const listed = (names: string[]): string => new Intl.ListFormat('en').format(names);

/** What to call a folder in a sentence. */
export function named(id: string, who: string, viewer: string): string {
  if (id === `u-${who}`) return who === viewer ? 'your own folder' : `${user(who).name}'s own folder`;
  const personal = above(id).find((one) => one.parent === 'users');
  return personal ? get(id).name : id === 'root' ? get('root').name : pathOf(id).slice(1);
}

/** What a set of folders is called. Says what is missing when that is
 * shorter. */
export function said(reach: string[], map: Spot, who: string, viewer: string): string {
  const all = flat(map).filter((one) => !one.closed);
  const lit = (at: Spot): boolean => covers(reach, at.id) || at.children.some(lit);
  const dark = all.filter((one) => !lit(one) && !all.some((up) => up.id !== one.id && !lit(up) && flat(up).includes(one)));
  const everything = who === viewer ? 'everything you can' : `everything ${user(who).name} can`;
  if (reach.includes('root')) return everything;
  if (dark.length > 0 && dark.length <= 2 && dark.length < reach.length) return `${everything} except ${listed(dark.map((one) => named(one.id, who, viewer)))}`;
  return reach.length <= 3 ? listed(reach.map((id) => named(id, who, viewer))) : `${reach.length} folders`;
}

export const within = (id: string, folder: string): boolean => above(id).some((one) => one.id === folder);
