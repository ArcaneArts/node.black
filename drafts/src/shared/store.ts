// Everything the drafts remember while the page is open. A reload starts over.

import { useSyncExternalStore } from 'react';
import { SHARES } from '../data/access.ts';
import { ITEMS, makeArchive } from '../data/tree.ts';
import type { Item, Level, Share, Sync } from '../data/types.ts';

const items = new Map<string, Item>();
const children = new Map<string, string[]>();
let shares = [...SHARES];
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

const RANK: Record<Level, number> = { read: 0, write: 1, admin: 2 };

/** Who has access here, and which node gave it to them. Personal folders do
 * not inherit. */
export function sharesOn(id: string): Share[] {
  const best = new Map<string, Share>();
  const path = above(id);
  const personal = path.findLastIndex((item) => item.kind === 'person' || item.kind === 'avatar');
  for (const item of path.slice(Math.max(personal, 0))) {
    for (const share of shares.filter((one) => one.on === item.id)) {
      if (share.onlyThis && item.id !== id) continue;
      const had = best.get(share.who);
      if (!had || RANK[share.level] >= RANK[had.level]) best.set(share.who, share);
    }
  }
  return [...best.values()].sort((a, b) => RANK[b.level] - RANK[a.level]);
}

export function setShares(change: (now: Share[]) => Share[]) {
  shares = change(shares);
  changed();
}
