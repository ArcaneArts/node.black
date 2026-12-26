// Files on their way from this device to a computer. They go on while somebody looks
// at something else in the app.

import { newId, type Wire } from '@node-black/client';

export interface Going {
  id: string;
  /** The folder it goes to. */
  into: string;
  name: string;
  /** From 0 to 1. */
  done: number;
  /** Why it did not work. */
  why?: string;
}

/** How many go at once. */
const AT_ONCE = 3;
let all: readonly Going[] = [];
const byFolder = new Map<string, readonly Going[]>();
const NONE: readonly Going[] = [];
const told = new Set<() => void>();
const waiting: (() => Promise<void>)[] = [];
const stops = new Map<string, AbortController>();
let busy = 0;

function set(next: readonly Going[]) {
  all = next;
  byFolder.clear();
  for (const one of all) byFolder.set(one.into, [...(byFolder.get(one.into) ?? []), one]);
  for (const tell of told) tell();
}
const change = (id: string, to: Partial<Going>) => set(all.map((one) => (one.id === id ? { ...one, ...to } : one)));
const forget = (id: string) => { stops.delete(id); set(all.filter((one) => one.id !== id)); };

export const watchGoing = (tell: () => void): (() => void) => {
  told.add(tell);
  return () => void told.delete(tell);
};
/** The same list for as long as nothing in it is different. */
export const goingIn = (folder: string): readonly Going[] => byFolder.get(folder) ?? NONE;

/** Stops one, or takes one that did not work off the list. */
export function stop(id: string): void {
  stops.get(id)?.abort();
  forget(id);
}

function next() {
  while (busy < AT_ONCE) {
    const work = waiting.shift();
    if (!work) return;
    busy += 1;
    void work().finally(() => { busy -= 1; next(); });
  }
}

export function send(wire: Wire, into: string, files: readonly File[]): void {
  for (const file of files) {
    // The same for each try, so that one which broke goes on where it was.
    const id = newId();
    const stopping = new AbortController();
    stops.set(id, stopping);
    set([...all, { id, into, name: file.name, done: 0 }]);
    waiting.push(async () => {
      if (stopping.signal.aborted) return;
      try {
        await wire.run('create', { in: into, name: file.name, kind: 'file', rename: true }, { request: id, bytes: file, signal: stopping.signal, onProgress: (sent, of) => change(id, { done: of > 0 ? sent / of : 1 }) });
        forget(id);
      } catch (e) {
        if (!stopping.signal.aborted) change(id, { why: e instanceof Error ? e.message : 'It did not arrive' });
      }
    });
  }
  next();
}
