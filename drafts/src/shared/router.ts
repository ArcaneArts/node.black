// The address is the path in the tree, so a draft can be linked to:
//   #/projects/api?case=offline

import { useSyncExternalStore } from 'react';
import { flushSync } from 'react-dom';

export interface Place {
  path: string;
  /** Which awkward case to show, if any. */
  shows: URLSearchParams;
}

const listeners = new Set<() => void>();
let place = read();

function read(): Place {
  const [path = '/', query = ''] = location.hash.slice(1).split('?');
  return { path: decodeURIComponent(path) || '/', shows: new URLSearchParams(query) };
}

function arrive() {
  place = read();
  for (const tell of listeners) tell();
}
addEventListener('popstate', () => inMotion(arrive));

export const href = (path: string, shows = ''): string =>
  `#${path.split('/').map(encodeURIComponent).join('/')}${shows && `?${shows}`}`;

/** The thing that is growing into a page, or shrinking back into its row. */
let growing: string | null = null;
export const grows = (id: string) => (growing === id ? { viewTransitionName: 'grows' } : undefined);
/** The same, for its picture. */
export const growsPicture = (id: string) => (growing === id ? { viewTransitionName: 'grows-picture' } : undefined);
/** Says which thing Back should shrink into, after moving on without leaving. */
export const nowGrown = (id: string) => { growing = id; };

const calm = matchMedia('(prefers-reduced-motion: reduce)');

function inMotion(change: () => void) {
  if (calm.matches || !document.startViewTransition) return change();
  document.startViewTransition(() => flushSync(change));
}

/** Goes somewhere. `from` is the node to grow out of, or shrink into. */
export function go(to: string, from: string | null = null) {
  growing = from;
  place = { ...place };
  flushSync(() => {
    for (const tell of listeners) tell();
  });
  inMotion(() => {
    history.pushState(null, '', to);
    arrive();
  });
}

/** Changes the address without a new step for Back, such as closing a dialog. */
export function replace(to: string) {
  history.replaceState(null, '', to);
  arrive();
}

export function usePlace(): Place {
  return useSyncExternalStore(
    (tell) => {
      listeners.add(tell);
      return () => listeners.delete(tell);
    },
    () => place,
  );
}
