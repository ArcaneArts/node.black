// What other apps share with us: somebody says where it goes, and Rust sends it there.

import { go, pickFolder, toRef } from '@node-black/app';
import { Client, memoryKeep, type Wire } from '@node-black/client';
import { say } from '@node-black/ui';
import { listen } from '@tauri-apps/api/event';
import { invoke } from '@tauri-apps/api/core';
import { Folder } from 'lucide-react';
import type { Shared } from './phone.ts';
import { toError } from './wire.ts';

/** Words become a note, named after what they say. */
export function nameOf({ title, text }: Pick<Shared, 'title' | 'text'>): string {
  const first = (title || text || '').trim().split('\n')[0] ?? '';
  const name = first.replace(/^https?:\/\/(www\.)?/, '').replace(/[/\\:*?"<>|\s]+/g, ' ').trim().replace(/^\.+/, '').slice(0, 60).trim();
  return `${name || 'Shared'}.md`;
}

const waiting: Shared[] = [];
let asking = false;

/** Asks where these go. If nobody is signed in yet, they wait until somebody is. */
export async function keepShared(wire: Wire, more: readonly Shared[] = []): Promise<void> {
  waiting.push(...more);
  if (asking || waiting.length === 0) return;
  let me;
  try {
    me = await wire.run('me', {});
  } catch {
    return;
  }
  const all = waiting.splice(0);
  const files = all.flatMap((one) => one.files);
  const notes = all.filter((one) => one.files.length === 0 && one.text);
  const count = files.length + notes.length;
  if (count === 0) return;
  asking = true;
  const name = files[0]?.name ?? nameOf(notes[0]!);
  const client = new Client({ wire, me: me.user.id, keep: memoryKeep() });
  pickFolder({
    client, node: null, top: me.top.ref, title: count === 1 ? `Save ${name}` : `Save ${count} things`, does: 'Save here',
    leadOf: () => ({ icon: Folder }),
    onPick: (folder) => void save(folder.ref, folder.name),
  });
  asking = false;

  async function save(to: string, where: string) {
    const close = say(count === 1 ? `Saving ${name}…` : `Saving ${count} things…`);
    let wrong = 0;
    for (const one of files) {
      const input = { in: to, name: one.name, rename: true };
      await invoke('run', { op: 'create', input, request: one.handed, handed: one.handed }).catch((e: unknown) => { wrong += 1; say(`${one.name} was not saved: ${toError(e).message}`); });
    }
    for (const one of notes) {
      await wire.run('create', { in: to, name: nameOf(one), text: `${one.text}\n`, rename: true }).catch((e: unknown) => { wrong += 1; say(`${nameOf(one)} was not saved: ${toError(e).message}`); });
    }
    close();
    if (wrong < count) {
      say(count - wrong === 1 ? `Saved in ${where}` : `Saved ${count - wrong} things in ${where}`);
      go(toRef(to));
    }
  }
}

/** Goes on with what waited, as soon as somebody has signed in. */
export const afterSignIn = (wire: Wire) => listen('signed-in', () => void keepShared(wire));
