// What this device holds, for the screens: where each thing is, "Always sync", and folders on the
// disk. The engine knows, and `src/engine.rs` asks it. Screens want an answer at once, so this
// remembers the last one.

import { browserTab, type Device } from '@node-black/app';
import { nodeOf, refOf } from '@node-black/client';
import type { Sync } from '@node-black/ui';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

/** `disk` on a computer, where what is kept is ordinary files as well. */
export function heldDevice({ disk }: { disk: boolean }): Device {
  const known = new Map<string, Sync | undefined>();
  let chosen: string[] = [];
  let onDisk = new Set<string>();
  let round = 0;
  let soon: ReturnType<typeof setTimeout> | undefined;
  const tells = new Set<() => void>();
  const tell = () => {
    round += 1;
    for (const one of tells) one();
  };

  const look = async () => {
    soon = undefined;
    const refs = [...known.keys()];
    const [now, all, folders] = await Promise.all([
      invoke<Record<string, Sync>>('keeps', { refs }),
      invoke<string[]>('chosen'),
      disk ? invoke<string[]>('plugin:desktop|on_disk') : [],
    ]);
    const same = refs.every((ref) => known.get(ref) === now[ref]) && all.join() === chosen.join() && folders.length === onDisk.size && folders.every((one) => onDisk.has(one));
    if (same) return;
    for (const ref of refs) known.set(ref, now[ref]);
    chosen = all;
    onDisk = new Set(folders);
    tell();
  };
  // A list with a hundred rows is one question.
  const later = (ms: number) => { soon ??= setTimeout(() => void look().catch(() => {}), ms); };
  void listen('changed', () => later(500));
  later(0);

  return {
    name: browserTab().name,
    of: (target) => {
      const ref = refOf(nodeOf(target));
      if (!known.has(ref)) {
        known.set(ref, undefined);
        later(30);
      }
      return known.get(ref);
    },
    kept: () => chosen,
    keep: (target, sync) => {
      const ref = refOf(nodeOf(target));
      known.set(ref, sync);
      tell();
      void invoke('always', { ref, on: sync === 'always' }).catch(() => {}).then(() => later(0));
    },
    // Rust says what came of it, in a notice, because it can take a while.
    ...(disk && {
      bring: (into: string) => void invoke('plugin:desktop|bring', { into: nodeOf(into) }).catch(() => {}),
      files: { has: (ref: string) => onDisk.has(nodeOf(ref)), show: (ref: string) => void invoke('plugin:desktop|show', { node: nodeOf(ref) }).catch(() => {}) },
    }),
    subscribe: (one) => {
      tells.add(one);
      return () => tells.delete(one);
    },
    round: () => round,
  };
}
