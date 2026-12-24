// Everything the drafts remember while the page is open. A reload starts over.

import { useSyncExternalStore } from 'react';
import { LIMITED, SHARES } from '../data/access.ts';
import { ITEMS, makeArchive } from '../data/tree.ts';
import type { Item, Level, Share, Sync } from '../data/types.ts';

const items = new Map<string, Item>();
const children = new Map<string, string[]>();
let shares = [...SHARES];
let limited: ReadonlySet<string> = new Set(LIMITED);
let version = 0;
const listeners = new Set<() => void>();

function add(item: Item) {
  items.set(item.id, item);
  if (item.parent === null) return;
  const beside = children.get(item.parent);
  if (beside) beside.push(item.id);
  else children.set(item.parent, [item.id]);
}
for (const item of ITEMS) add(item);

function changed() {
  version += 1;
  for (const tell of listeners) tell();
}

/** Draws the component again whenever anything in the store changes. */
export function useStore(): number {
  return useSyncExternalStore(
    (tell) => {
      listeners.add(tell);
      return () => listeners.delete(tell);
    },
    () => version,
  );
}

const MISSING: Item = { id: 'missing', name: 'missing', kind: 'folder', parent: 'root', bytes: 0, by: 'sam', at: 0, sync: 'online' };

export const find = (id: string): Item | undefined => items.get(id);
export const get = (id: string): Item => items.get(id) ?? MISSING;

export function inside(id: string): Item[] {
  if (id === 'archive' && !children.has(id)) for (const item of makeArchive()) add(item);
  return (children.get(id) ?? []).flatMap((child) => items.get(child) ?? []);
}

/** From the organization down to the thing itself. */
export function above(id: string): Item[] {
  const out: Item[] = [];
  for (let at = items.get(id); at; at = at.parent === null ? undefined : items.get(at.parent)) out.unshift(at);
  return out;
}

export const pathOf = (id: string): string =>
  `/${above(id).slice(1).map((item) => item.name).join('/')}`;

export function atPath(path: string): Item | undefined {
  let at = items.get('root');
  for (const name of path.split('/').filter(Boolean)) {
    if (!at) return undefined;
    at = inside(at.id).find((item) => item.name === name);
  }
  return at;
}

export const opensAsFolder = (item: Item): boolean =>
  ['folder', 'repository', 'calendar', 'inbox'].includes(item.kind);

/** What a thing takes up, with everything inside it. */
export function bytesOf(item: Item): number {
  return item.bytes + (item.id === 'archive' ? 0 : inside(item.id).reduce((sum, one) => sum + bytesOf(one), 0));
}

export function edit(id: string, change: Partial<Item>) {
  const item = items.get(id);
  if (!item) return;
  items.set(id, { ...item, ...change });
  changed();
}

export function create(item: Item) {
  add(item);
  changed();
}

export function move(id: string, to: string) {
  const item = items.get(id);
  if (!item || item.parent === null) return;
  children.set(item.parent, (children.get(item.parent) ?? []).filter((one) => one !== id));
  add({ ...item, parent: to });
  changed();
}

/** Takes something out of the tree. Returns what puts it back. */
export function trash(id: string): () => void {
  const parent = items.get(id)?.parent;
  if (!parent) return () => {};
  const before = children.get(parent) ?? [];
  children.set(parent, before.filter((one) => one !== id));
  changed();
  return () => {
    children.set(parent, before);
    changed();
  };
}

/** Sets where a thing is kept, with everything inside it. */
export function setSync(id: string, sync: Sync) {
  const deep = (one: string) => {
    const item = items.get(one);
    if (!item || item.closed) return;
    items.set(one, { ...item, sync });
    for (const child of children.get(one) ?? []) deep(child);
  };
  deep(id);
  changed();
}

export const RANK: Record<Level, number> = { read: 0, write: 1, admin: 2 };

type Best = Map<string, Share>;

function stronger(best: Best, share: Share) {
  const had = best.get(share.who);
  if (!had || RANK[share.level] >= RANK[had.level]) best.set(share.who, share);
}

/** What someone put on this thing itself. */
export const sharesAt = (id: string): Share[] => shares.filter((one) => one.on === id);

/** What everyone has from the folders above, before this thing limits it.
 * Personal folders do not inherit. */
export function sharesAbove(id: string): Share[] {
  const best: Best = new Map();
  const path = above(id);
  const personal = path.findLastIndex((item) => item.kind === 'person' || item.kind === 'avatar');
  for (const item of path.slice(Math.max(personal, 0), -1)) {
    if (limited.has(item.id)) for (const one of [...best.values()]) if (one.level !== 'admin') best.delete(one.who);
    for (const share of sharesAt(item.id)) if (!share.onlyThis) stronger(best, share);
  }
  return [...best.values()];
}

/** Who has access here, and which node gave it to them. */
export function sharesOn(id: string): Share[] {
  const best: Best = new Map();
  for (const share of sharesAbove(id)) if (share.level === 'admin' || !limited.has(id)) stronger(best, share);
  for (const share of sharesAt(id)) stronger(best, share);
  return [...best.values()].sort((a, b) => RANK[b.level] - RANK[a.level]);
}

export function setShares(change: (now: Share[]) => Share[]) {
  shares = change(shares);
  changed();
}

/** Limited to its own list: only Admins get in from above. */
export const isLimited = (id: string): boolean => limited.has(id);

export function setLimited(id: string, on: boolean) {
  const next = new Set(limited);
  if (on) next.add(id);
  else next.delete(id);
  limited = next;
  changed();
}
