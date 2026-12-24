import { useSyncExternalStore } from 'react';

/** A value that lives outside the page, such as the notices on screen. */
export interface Held<T> {
  get: () => T;
  set: (change: (now: T) => T) => void;
  use: () => T;
}

export function held<T>(start: T): Held<T> {
  let now = start;
  const listeners = new Set<() => void>();
  const listen = (tell: () => void) => {
    listeners.add(tell);
    return () => listeners.delete(tell);
  };
  const get = () => now;
  return {
    get,
    set: (change) => {
      now = change(now);
      for (const tell of listeners) tell();
    },
    use: () => useSyncExternalStore(listen, get),
  };
}
