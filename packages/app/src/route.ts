// Addresses. What is in the tree has its path in it, so an address can be read:
//   /at/projects/api/README.md     something in the tree
//   /apps/calendar/week            an app, and where in it
//   /node/k29x                     a link that survives renaming
//   /node/k29x/src/main.rs         the same, to something in a repository
//   /search?q=harbor+from%3Adana   everything that a search finds

import { nodeOf, partOf, refOf } from '@node-black/client';
import { travel } from '@node-black/ui';
import { useSyncExternalStore } from 'react';

export type Route =
  | { is: 'tree'; path: string; query: URLSearchParams }
  | { is: 'app'; app: string; at: string; query: URLSearchParams }
  | { is: 'node'; ref: string; query: URLSearchParams }
  | { is: 'page'; page: string; query: URLSearchParams };

const encode = (path: string) => path.split('/').map(encodeURIComponent).join('/');

/** The address of a path in the tree. */
export const toPath = (path: string, query = ''): string => `/at${path === '/' ? '' : encode(path)}${query && `?${query}`}`;
export const toApp = (app: string, at = ''): string => `/apps/${encodeURIComponent(app)}${at && `/${encode(at)}`}`;
/** The page with everything that a search finds, or only what is in `under`. */
export function toSearch(text = '', under?: string | null): string {
  const query = new URLSearchParams({ ...(text && { q: text }), ...(under && { in: under }) }).toString();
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
  if (first === undefined || first === 'at') return { is: 'tree', path: `/${parts.slice(1).join('/')}`, query };
  if (first === 'apps' && second !== undefined) return { is: 'app', app: second, at: rest.join('/'), query };
  // A ref is written the way an address is, so it stays as it came.
  if (first === 'node' && second !== undefined) return { is: 'node', ref: `node:${path.replace(/^\/node\//, '').replace(/\/$/, '').replace(/^([^/%]+)%23/, '$1#')}`, query };
  return { is: 'page', page: parts.join('/'), query };
}

const listeners = new Set<() => void>();
const here = () => `${location.pathname}${location.search}`;
let now = { address: '/', route: readRoute('/') };
function arrive() {
  now = { address: here(), route: readRoute(here()) };
  for (const tell of listeners) tell();
}
if (typeof window !== 'undefined') {
  now = { address: here(), route: readRoute(here()) };
  addEventListener('popstate', (e) => {
    // After a swipe, the browser or the app around us has moved the page already.
    travel(arrive, { still: still !== undefined || e.hasUAVisualTransition });
    still?.();
  });
}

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

/** Goes somewhere. `from` is the node to grow out of, or to shrink back into. */
export function go(to: string, from?: string): void {
  travel(() => {
    // Two quick presses on one thing are one step for Back.
    const here = new URL(to, location.href).href === location.href;
    history[here ? 'replaceState' : 'pushState'](null, '', to);
    arrive();
  }, {
    from,
    redraw: () => {
      now = { ...now };
      for (const tell of listeners) tell();
    },
  });
}

/** Changes the address without a new step for Back, such as after a rename or
 * when a dialog closes. */
export function replace(to: string): void {
  // Back was pressed and is being drawn. The address is the one of the page
  // before already, and the page that goes away has no say in it.
  if (here() !== now.address) return;
  history.replaceState(null, '', to);
  arrive();
}

const listen = (tell: () => void) => {
  listeners.add(tell);
  return () => listeners.delete(tell);
};
export const useRoute = (): Route => useSyncExternalStore(listen, () => now).route;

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
