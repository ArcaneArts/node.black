// What somebody chose in the conflicts of a pull request and did not save yet.
// It waits here, so looking at the changes in between loses nothing.

import { useMemo, useSyncExternalStore } from 'react';
import type { Chosen, Picks, Side } from './conflict.ts';

export interface Answers {
  picks: Picks;
  /** For everything that nothing was chosen for. */
  rest: Side | null;
}

const NONE: Answers = { picks: new Map(), rest: null };
const all = new Map<string, Answers>();
const listeners = new Set<() => void>();
const listen = (tell: () => void) => {
  listeners.add(tell);
  return () => listeners.delete(tell);
};
if (typeof window !== 'undefined') {
  addEventListener('beforeunload', (e) => { if ([...all.values()].some((one) => one.picks.size > 0)) e.preventDefault(); });
}

export interface Answering extends Answers {
  /** Null takes a choice back. */
  pick: (key: string, to: Chosen | null) => void;
  setRest: (to: Side | null) => void;
  forget: () => void;
}

/** `about` is the ref of the pull request. */
export function useAnswers(about: string): Answering {
  const now = useSyncExternalStore(listen, () => all.get(about) ?? NONE);
  return useMemo(() => {
    const set = (to: Answers | null) => {
      if (to) all.set(about, to);
      else all.delete(about);
      for (const tell of listeners) tell();
    };
    return {
      ...now,
      pick: (key, to) => {
        // Two in a row, before anything is drawn again, both count.
        const { picks, rest } = all.get(about) ?? NONE;
        set({ rest, picks: new Map([...[...picks].filter(([one]) => one !== key), ...(to === null ? [] : [[key, to] as const])]) });
      },
      setRest: (rest) => set({ picks: (all.get(about) ?? NONE).picks, rest }),
      forget: () => set(null),
    };
  }, [about, now]);
}
