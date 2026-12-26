// What an avatar, or a key of it, can reach. The map, the sentences
// and choosing folders all read this. It knows nothing about the screen.

import type { Access, Entry, Level, Limits, Opened } from '@node-black/client';
import { nodeOf } from '@node-black/client';

/** One folder on the map. */
export interface Spot {
  /** The ID of the node. */
  id: string;
  name: string;
  children: Spot[];
  /** Whoever is looking cannot open it, so nothing in it is told. */
  shut?: true;
  /** The avatar cannot get in, whatever it is given. */
  closed?: true;
  /** Somebody shared it out of their own folder. It is on the map at the top, and
   * not really in there. */
  alone?: true;
  /** How many beside it are not shown. */
  more?: number;
}

/** What somebody may do in one folder, and why. */
export interface Has {
  level: Level | null;
  /** Given at this very folder. */
  given?: { level: Level; until: number | null } | undefined;
  /** People who are kept out and could get in through this avatar. */
  through: string[];
  /** It asked for access here and has none. */
  asked: number;
}

const DEEP = 3;
const WIDE = 12;
const order = new Intl.Collator('en', { numeric: true, sensitivity: 'base' });

/** A map from every folder somebody can see. `own` is the avatar's own folder,
 * which comes first because it is the most private. */
export function mapOf({ top, folders, own, users }: { top: { id: string; name: string }; folders: readonly Entry[]; own: { id: string; name: string; open: boolean } | null; users: string }): Spot {
  const inside = new Map<string, Entry[]>();
  for (const one of folders) {
    if (nodeOf(one.ref) === top.id) continue;
    // Something shared alone has no folder above it that somebody may know.
    const last = one.above.at(-1);
    const up = last ? nodeOf(last.ref) : top.id;
    inside.set(up, [...(inside.get(up) ?? []), one]);
  }
  const spot = (id: string, name: string, depth: number, extra: Partial<Spot> = {}): Spot => {
    const all = (inside.get(id) ?? []).filter((one) => nodeOf(one.ref) !== users && one.kind !== 'user')
      .toSorted((a, b) => Number(a.level === null) - Number(b.level === null) || order.compare(a.name, b.name));
    // A folder with a single folder in it says nothing more by being split.
    const shown = depth < DEEP && (all.length > 1 || depth === 0) ? all.slice(0, WIDE) : [];
    return {
      id, name, ...extra, ...(all.length > shown.length && shown.length > 0 && { more: all.length - shown.length }),
      children: shown.map((one) => spot(nodeOf(one.ref), one.name, depth + 1, { ...(one.level === null && { shut: true, children: [] }), ...(one.above.length === 0 && { alone: true }) })),
    };
  };
  const all = spot(top.id, top.name, 0);
  return own ? { ...all, children: [own.open ? spot(own.id, own.name, 1) : { id: own.id, name: own.name, shut: true, children: [] }, ...all.children] } : all;
}

/** What is straight inside of one of them, by name. */
export const insideOf = (map: Spot, id: string): string[] => flat(map).find((one) => one.id === id)?.children.map((one) => one.name) ?? [];
export const flat = (at: Spot): Spot[] => [at, ...at.children.flatMap(flat)];
export const leaves = (at: Spot): number => (at.children.length === 0 ? 1 : at.children.reduce((sum, one) => sum + leaves(one), 0));
/** From the top down to a folder, with itself at the end. */
export function wayTo(map: Spot, id: string): Spot[] {
  if (map.id === id) return [map];
  for (const child of map.children) {
    const way = wayTo(child, id);
    if (way.length > 0) return [map, ...way];
  }
  return [];
}

const RANK: Record<Level, number> = { read: 1, write: 2, admin: 3 };

/** What the list of a folder says about one avatar. */
export function hasIn(access: Access | undefined, user: string): Has {
  const found = access?.users.find((one) => one.user.id === user);
  const inside = new Set(access?.users.map((one) => one.user.id));
  return {
    level: found?.level ?? null,
    given: found?.here ? { level: found.here.level, until: found.here.until } : undefined,
    through: found ? found.connects.filter((one) => !inside.has(one.id)).map((one) => one.id) : [],
    asked: found ? 0 : (access?.asked.find((one) => one.user.id === user)?.times ?? 0),
  };
}

/** A key has at most what its avatar has, in the folders it was given. */
export function throughLimits(own: Level | null, limits: Limits, map: Spot, id: string): Level | null {
  if (!own || (limits.only !== null && !covers(limits.only, map, id))) return null;
  return RANK[own] < RANK[limits.level] ? own : limits.level;
}

export const covers = (only: readonly string[], map: Spot, id: string): boolean => wayTo(map, id).some((one) => only.includes(one.id));

/** Closes one folder. There are no "deny" rules, so what is left is spelled
 * out: everything beside it, all the way up. */
export function without(only: readonly string[], map: Spot, id: string): string[] {
  const keep = only.filter((one) => !wayTo(map, one).some((up) => up.id === id));
  const from = wayTo(map, id).findLast((one) => keep.includes(one.id));
  if (!from) return keep;
  const out = keep.filter((one) => one !== from.id);
  const walk = (at: Spot) => {
    for (const child of at.children) {
      if (child.id === id || child.closed) continue;
      if (flat(child).some((one) => one.id === id)) walk(child);
      else out.push(child.id);
    }
  };
  walk(from);
  return out;
}
export const withIt = (only: readonly string[], map: Spot, id: string): string[] => [...only.filter((one) => !wayTo(map, one).some((up) => up.id === id)), id];

/** How often things were opened, by the folder on the map they are in, or null
 * if the server does not say where they are. */
export function openedBy(items: readonly Opened[], map: Spot): Map<string, number> | null {
  const all = new Set(flat(map).map((one) => one.id));
  const out = new Map<string, number>();
  for (const one of items) {
    const above = (one as Opened & { above?: { ref: string }[] }).above;
    if (!above) return null;
    const at = above.map((up) => nodeOf(up.ref)).findLast((id) => all.has(id));
    if (at) out.set(at, (out.get(at) ?? 0) + one.times);
  }
  return out;
}

/** The fewest folders that still hold everything it opened. */
export function used(opened: ReadonlyMap<string, number>, map: Spot): string[] {
  const all = [...opened].filter(([, times]) => times > 0).map(([id]) => id);
  return all.filter((id) => !wayTo(map, id).some((up) => up.id !== id && all.includes(up.id)));
}

/** Whether what it used is clearly less than what it may use. */
export function isLoose(only: readonly string[] | null, least: readonly string[], map: Spot): boolean {
  if (least.length === 0) return false;
  const count = (ids: readonly string[]) => ids.reduce((sum, id) => { const spot = wayTo(map, id).at(-1); return sum + (spot ? leaves(spot) : 0); }, 0);
  return count(least) <= (only === null ? leaves(map) : count(only)) * 0.7 && !(only?.length === least.length && least.every((id) => only.includes(id)));
}

/** What to call a folder in a sentence: its path, without the top. */
export function called(map: Spot, id: string, own: string | undefined): string {
  if (id === own) return wayTo(map, id).at(-1)?.name.replace(/^Your/, 'your') ?? 'its own folder';
  const way = wayTo(map, id);
  return way.length <= 1 ? map.name : way.slice(way[1]?.id === own ? 2 : 1).map((one) => one.name).join('/');
}

/** The outermost folders inside one that somebody has, and cannot reach. */
export function keptOut(spot: Spot, reaches: (id: string) => boolean): Spot[] {
  return spot.children.filter((one) => !one.alone).flatMap((one) => (reaches(one.id) ? keptOut(one, reaches) : [one]));
}

/** What was given to an avatar, sorted for one sentence. A folder is named only
 * if it says more than the folder around it already did. */
export function toSay(given: readonly Spot[], map: Spot, has: (id: string) => Pick<Has, 'level' | 'given'>): { change: Spot[]; open: Spot[]; only: Spot[]; decide: Spot[] } {
  const around = (spot: Spot) => {
    const up = wayTo(map, spot.id).at(-2);
    // Access that ends does not stand for access that stays.
    const ends = up && wayTo(map, up.id).findLast((one) => has(one.id).given)?.id;
    return up && !(ends && has(ends).given?.until) ? has(up.id).level : null;
  };
  const says = (spot: Spot, least: Level) => RANK[has(spot.id).level ?? 'read'] >= RANK[least] && RANK[around(spot) ?? 'read'] < RANK[least];
  const reads = given.filter((spot) => has(spot.id).level === 'read' && around(spot) !== 'read');
  return {
    change: given.filter((spot) => says(spot, 'write')),
    open: reads.filter((spot) => around(spot) === null),
    only: reads.filter((spot) => around(spot) !== null),
    decide: given.filter((spot) => says(spot, 'admin')),
  };
}
