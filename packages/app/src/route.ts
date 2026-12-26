// Addresses. What is in the tree has its path in it, behind the name of the
// organization, so an address can be read:
//   /tidewater/projects/README.md  something in the tree
//   /at/projects/README.md         the same, whatever the organization is called
//   /apps/calendar/week            an app, and where in it
//   /node/k29x                     a link that survives renaming
//   /node/k29x/src/main.rs         the same, to something in a repository
//   /search?q=harbor+from%3Adana   everything that a search finds

import { nodeOf, partOf, refOf } from '@node-black/client';
import { travel } from '@node-black/ui';
import { useSyncExternalStore } from 'react';

export type Route =
  /** `or` is the path if the first word is what the organization was called once. */
  | { is: 'tree'; path: string; query: URLSearchParams; or?: string }
  | { is: 'app'; app: string; at: string; query: URLSearchParams }
  | { is: 'node'; ref: string; query: URLSearchParams }
  | { is: 'page'; page: string; query: URLSearchParams };

/** What addresses begin with that are not in the tree: pages of the app, and what the
 * server has there. An organization with such a name has `/at`. */
const TAKEN = new Set([
  'at', 'apps', 'node', 'search', 'shared', 'notices', 'call', 'trash', 'settings', 'invite', 'in', 'open',
  'v1', 'auth', 'dav', 'dial', 'git', 'mcp', 'uploads', 'assets', 'frames',
]);
/** The name of the organization, as addresses have it. */
let top = 'at';

const encode = (path: string) => path.split('/').map(encodeURIComponent).join('/');

/** The address of a path in the tree. */
export const toPath = (path: string, query = ''): string => `/${encodeURIComponent(top)}${path === '/' ? '' : encode(path)}${query && `?${query}`}`;
export const toApp = (app: string, at = ''): string => `/apps/${encodeURIComponent(app)}${at && `/${encode(at)}`}`;
/** The page with everything that a search finds, or only what is in `under`. In an
 * app for one job that is what belongs to it, until somebody looks `everywhere`. */
export function toSearch(text = '', under?: string | null, everywhere = false): string {
  const query = new URLSearchParams({ ...(text && { q: text }), ...(under && { in: under }), ...(everywhere && { everywhere: '' }) }).toString().replace(/=$/, '');
  return `/search${query && `?${query}`}`;
}
/** For a link that somebody keeps. */
export const toRef = (ref: string): string => `/node/${ref.replace(/^node:/, '').replace('#', '%23')}`;

export function readRoute(address: string): Route {
  const [path = '/', search = ''] = address.split('?');
  const query = new URLSearchParams(search);
  const parts = path.split('/').filter(Boolean).map((part) => {
    try {
      return decodeURIComponent(part);
    } catch {
      return part;
    }
  });
  const [first, second, ...rest] = parts;
  const below = `/${parts.slice(1).join('/')}`;
  if (first === undefined || first === 'at' || first === top) return { is: 'tree', path: below, query };
  if (first === 'apps' && second !== undefined) return { is: 'app', app: second, at: rest.join('/'), query };
  // A ref is written the way an address is, so it stays as it came.
  if (first === 'node' && second !== undefined) return { is: 'node', ref: `node:${path.replace(/^\/node\//, '').replace(/\/$/, '').replace(/^([^/%]+)%23/, '$1#')}`, query };
  if (TAKEN.has(first)) return { is: 'page', page: parts.join('/'), query };
  // A path as somebody types it, or an old name of the organization.
  return { is: 'tree', path: `/${parts.join('/')}`, query, or: below };
}

/** What the organization is called. From then on, addresses begin with it. */
export function nameTop(name: string): void {
  const word = name.normalize('NFC').toLowerCase().replace(/[^\p{L}\p{N}]+/gu, '-').replace(/^-|-$/g, '');
  const next = word === '' || TAKEN.has(word) ? 'at' : word;
  if (next === top) return;
  top = next;
  if (typeof window !== 'undefined') now = { address: here(), route: readRoute(here()) };
}

/** Pages that drivers bring have addresses of their own as well. */
export function takePages(names: readonly string[]): void {
  if (names.every((one) => TAKEN.has(one))) return;
  for (const one of names) TAKEN.add(one);
  if (TAKEN.has(top)) top = 'at';
  if (typeof window !== 'undefined') now = { address: here(), route: readRoute(here()) };
}

const listeners = new Set<() => void>();
const here = () => `${location.pathname}${location.search}`;

/** The pages behind this one, each at its number. A page that was loaded again
 * knows its number, and not what is behind it. */
const trail: string[] = [];
const place = (): number => (history.state as { step?: number } | null)?.step ?? 0;
/** Whether there is a page of ours to go back to. `history.length` also counts what
 * is ahead. */
export const isBehind = (): boolean => place() > 0;
let now = { address: '/', route: readRoute('/') };
function arrive() {
  now = { address: here(), route: readRoute(here()) };
  for (const tell of listeners) tell();
}
if (typeof window !== 'undefined') {
  now = { address: here(), route: readRoute(here()) };
  trail[place()] = here();
  addEventListener('popstate', (e) => {
    const [over, waits] = [lying, leaving];
    [lying, leaving] = [null, null];
    over?.();
    if ((over || waits) && here() === now.address) {
      still?.();
      for (const one of waits ?? []) one();
      return;
    }
    // After a swipe, the browser or the app around us has moved the page already.
    travel(arrive, { still: still !== undefined || e.hasUAVisualTransition });
    still?.();
    for (const one of waits ?? []) one();
  });
}

/** Closes what lies over the page. It has a step of its own, at the same address, so
 * Back takes it away and nothing else. */
let lying: (() => void) | null = null;
/** It closed by itself, and the browser is on its way back out of that step. What
 * comes meanwhile waits here. */
let leaving: (() => void)[] | null = null;

/** For something that lies over a page, such as a quick look. Back closes it. Returns
 * what to call when it closed in another way. */
export function over(close: () => void): () => void {
  let gone = false;
  const begin = () => {
    if (gone) return;
    const step = place() + 1;
    history.pushState({ step }, '', location.href);
    trail.length = step;
    trail[step] = here();
    lying = close;
  };
  if (leaving) leaving.push(begin);
  else begin();
  return () => {
    gone = true;
    if (lying !== close) return;
    lying = null;
    leaving = [];
    history.back();
  };
}
/** An address without the dialog that is open over it. */
const bare = (address: string): string => {
  const { pathname, searchParams } = new URL(address, location.href);
  searchParams.delete('share');
  return `${pathname}?${searchParams}`;
};

let still: (() => void) | undefined;
/** Goes back a page without moving anything, for an app where a finger has moved
 * it away already. Done once the page before it is drawn. */
export const backStill = (): Promise<void> => new Promise((done) => {
  still = () => {
    still = undefined;
    done();
  };
  history.back();
});

/** Use still for a destination that needs focus during the same key or tap. */
export function go(to: string, options?: { still?: boolean }): void {
  if (leaving) return void leaving.push(() => go(to, options));
  // Who has something is a dialog above it, and both stay.
  if (lying && bare(to) === bare(location.href)) return replace(to);
  travel(() => {
    // Its step becomes the one of the page that comes.
    const over = lying;
    lying = null;
    // Two quick presses on one thing are one step for Back.
    const same = over !== null || new URL(to, location.href).href === location.href;
    const step = place() + (same ? 0 : 1);
    history[same ? 'replaceState' : 'pushState']({ step }, '', to);
    trail.length = step;
    trail[step] = here();
    over?.();
    arrive();
  }, options);
}

/** Changes the address without a new step for Back, such as after a rename or
 * when a dialog closes. */
export function replace(to: string): void {
  if (leaving) return void leaving.push(() => replace(to));
  // Back was pressed and is being drawn. The address is the one of the page
  // before already, and the page that goes away has no say in it.
  if (here() !== now.address) return;
  history.replaceState({ step: place() }, '', to);
  trail[place()] = here();
  arrive();
}

/** The arrow at the top, in an app for one job, where nothing else leads around.
 * It goes to where it says if that is behind this page, over whatever else was
 * opened in the app since. Somebody who came from a search or a notice goes back to
 * that first. Without a place it is one page. So the first page stays the first.
 * `home` is where it ends if nothing is behind. */
export function back(to: string | undefined, home: string): void {
  const at = place();
  const isTop = (one: string) => { const route = readRoute(one); return route.is === 'tree' && route.path === '/'; };
  const plain = (one: string) => (isTop(one) ? home : one);
  const isOwn = (one: string) => plain(one).split('?')[0] === home || one.startsWith(`${home}/`);
  for (let i = at - 1; to !== undefined && i >= 0; i -= 1) {
    const one = trail[i];
    if (one === undefined || !isOwn(one)) break;
    if (plain(one) === to) return history.go(i - at);
  }
  if (at > 0) return history.back();
  replace(to !== undefined && isOwn(to) ? to : home);
}

const listen = (tell: () => void) => {
  listeners.add(tell);
  return () => listeners.delete(tell);
};
export const useRoute = (): Route => useSyncExternalStore(listen, () => now).route;
/** The app somebody is in, which stays the same while they look around in it. */
export const useInApp = (): string | undefined => useSyncExternalStore(listen, () => (now.route.is === 'app' ? now.route.app : undefined));

/** The same address with some of its query changed. Null removes one. */
export function withQuery(query: URLSearchParams, change: Readonly<Record<string, string | null>>): string {
  const next = new URLSearchParams(query);
  for (const [name, value] of Object.entries(change)) {
    if (value === null) next.delete(name);
    else next.set(name, value);
  }
  const text = next.toString().replace(/=(?=&|$)/g, '');
  return `${location.pathname}${text && `?${text}`}`;
}

/** The rest of a target that leads into a node, or null if it leads elsewhere.
 * It saves asking the server about every place in something already open. */
export function below(target: string, node: { ref: string; path: string }): string | null {
  if (target.startsWith('/')) return target.startsWith(`${node.path}/`) ? target.slice(node.path.length + 1) : null;
  const part = partOf(target);
  return part.kind === 'path' && refOf(nodeOf(target)) === node.ref ? part.path : null;
}
