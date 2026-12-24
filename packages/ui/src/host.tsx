// What components need from the app around them. A screen never sees this.

import { createContext, type MouseEvent, type ReactNode, useContext, useMemo } from 'react';
import type { Person } from './types.ts';
import { type Clock, type Words, wordsFor } from './words.ts';

export interface Host extends Clock {
  /** Goes to an address in the app. `from` is the ID of the thing to grow out
   * of, or to shrink back into. */
  go: (to: string, from?: string) => void;
  /** Turns an address in the app into one a browser can open. */
  href: (to: string) => string;
  person: (id: string) => Person;
  /** Who is looking. */
  me: string;
  /** What to call this device in a sentence, such as `this Mac`. */
  device: string;
}

const Context = createContext<Host | null>(null);

export function HostProvider({ host, children }: { host: Host; children: ReactNode }) {
  return <Context value={host}>{children}</Context>;
}

export function useHost(): Host {
  const host = useContext(Context);
  if (!host) throw new Error('Put <Ui host={…}> around the app');
  return host;
}

/** Times, said the way this person reads them. */
export function useWords(): Words {
  const { now, timeZone, hour12 } = useHost();
  return useMemo(() => wordsFor({ now, timeZone, hour12 }), [now, timeZone, hour12]);
}

export const usePerson = (id: string): Person => useHost().person(id);

/** What a link needs: a real address to copy or open in a new tab, and a click
 * that stays in the app. */
export function useLink(): (to: string, from?: string) => { href: string; onClick: (e: MouseEvent) => void } {
  const { go, href } = useHost();
  return (to, from) => ({
    href: href(to),
    onClick: (e) => {
      if (e.defaultPrevented || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
      e.preventDefault();
      go(to, from);
    },
  });
}
