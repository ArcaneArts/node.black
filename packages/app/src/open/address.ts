// Where a link for anybody leads, and what is in it:
//   /open/link_k29x                 what the link shows
//   /open/link_k29x/at/deep/a.md    something in it

import type { Entry } from '@node-black/client';
import type { Route } from '../route.ts';

export interface Open {
  /** The secret part of the link. */
  link: string;
  /** The path in what it shows, which is the top for whoever has the link. */
  path: string;
}

/** What an address opens, if it is one of these. */
export function readOpen(route: Route): Open | null {
  if (route.is !== 'page') return null;
  const [first, link, at, ...rest] = route.page.split('/');
  if (first !== 'open' || !link) return null;
  return { link, path: at === 'at' ? `/${rest.join('/')}` : '/' };
}

export const toOpen = (link: string, path = '/'): string => `/open/${encodeURIComponent(link)}${path === '/' ? '' : `/at${path.split('/').map(encodeURIComponent).join('/')}`}`;

/** The path of something, from what the link shows. The first name above it is
 * what the link itself leads to. */
export const pathIn = (node: Pick<Entry, 'above' | 'name'>): string => (node.above.length === 0 ? '/' : `/${[...node.above.slice(1).map((one) => one.name), node.name].join('/')}`);
