// Addresses. What is in the tree has its path in it, so an address can be read:
//   /at/projects/api/README.md     something in the tree
//   /apps/calendar/week            an app, and where in it
//   /node/k29x                     a link that survives renaming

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
/** For a link that somebody keeps. */
export const toRef = (ref: string): string => `/node/${ref.replace(/^node:/, '').split(/([/#])/).map((part) => (part === '/' ? part : encodeURIComponent(part))).join('')}`;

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
  if (first === 'node' && second !== undefined) return { is: 'node', ref: `node:${[second, ...rest].join('/')}`, query };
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
  addEventListener('popstate', () => travel(arrive));
}

/** Goes somewhere. `from` is the node to grow out of, or to shrink back into. */
export function go(to: string, from?: string): void {
  travel(() => {
    history.pushState(null, '', to);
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
