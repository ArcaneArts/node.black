// What this device holds. The desktop app and the installed web app can keep
// things, and an ordinary browser tab cannot promise to.

import type { Sync } from '@node-black/ui';

export interface Device {
  /** In a sentence: `this Mac`, `this phone`. */
  name: string;
  /** Where a node is, or nothing if this device does not keep track. */
  of: (ref: string) => Sync | undefined;
  /** The refs of what is always synced, without what is inside of those. */
  kept: () => readonly string[];
  /** Missing where nothing can be kept. */
  keep?: ((ref: string, sync: Sync) => void) | undefined;
  /** Asks for a folder of this computer and keeps it in step with a new one in
   * here. The folder stays where it is. Only a computer has folders. */
  bring?: ((into: string) => void) | undefined;
  /** What is on the disk as ordinary files, and the way to see it there. */
  files?: { has: (ref: string) => boolean; show: (ref: string) => void } | undefined;
  subscribe: (tell: () => void) => () => void;
  /** Goes up with every change. */
  round: () => number;
}

const nameOf = (): string => {
  const agent = typeof navigator === 'undefined' ? '' : navigator.userAgent;
  if (/iPhone/.test(agent)) return 'this iPhone';
  if (/iPad/.test(agent)) return 'this iPad';
  if (/Android/.test(agent)) return 'this phone';
  if (/Mac/.test(agent)) return 'this Mac';
  return 'this computer';
};

/** A browser tab: it shows what it has, and makes no promise about it. */
export const browserTab = (): Device => ({ name: nameOf(), of: () => undefined, kept: () => [], subscribe: () => () => {}, round: () => 0 });

/** Keeps track in memory, for the stand-in. `inside` gives what is in a folder,
 * because keeping one keeps everything in it. */
export function madeUpDevice(start: Readonly<Record<string, Sync>>, inside: (ref: string) => readonly string[], name = nameOf()): Device {
  const all = new Map(Object.entries(start));
  const listeners = new Set<() => void>();
  let round = 0;
  const set = (ref: string, sync: Sync) => {
    all.set(ref, sync);
    for (const one of inside(ref)) set(one, sync);
  };
  return {
    name,
    of: (ref) => all.get(ref) ?? 'online',
    kept: () => {
      const always = [...all].filter(([, sync]) => sync === 'always').map(([ref]) => ref);
      const within = new Set(always.flatMap(inside));
      return always.filter((ref) => !within.has(ref));
    },
    keep: (ref, sync) => {
      set(ref, sync);
      round += 1;
      for (const tell of listeners) tell();
    },
    subscribe: (tell) => {
      listeners.add(tell);
      return () => listeners.delete(tell);
    },
    round: () => round,
  };
}
