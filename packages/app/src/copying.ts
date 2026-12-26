// Copying files and folders, between places in the tree and the computers in it. The
// server does it, and this says how it went.

import type { Client, Copying, Entry } from '@node-black/client';
import { count, type Lead, say } from '@node-black/ui';
import { pickFolder } from './places.tsx';

/** How often to ask how far it is, in milliseconds. */
const EVERY = 1_500;

/** What became of it, in one line. */
export function saidOf({ names, to_name: to, files, left_out: left, why }: Copying): string {
  const what = names.length === 1 ? (names[0] ?? '') : `${names.length} things`;
  if (why) return `${what} was not copied: ${why}`;
  const missing = left.length > 0 && ` ${count(left.length, 'thing')} could not be: ${left[0]?.path}, because ${left[0]?.why}`;
  return `${files === 1 || (files === 0 && !missing) ? what : count(files, 'file')} copied to ${to}.${missing || ''}`;
}

async function follow(client: Client, id: string): Promise<void> {
  for (;;) {
    await new Promise((later) => setTimeout(later, EVERY));
    // Without a connection it goes on, and this asks again.
    const all = await client.wire.run('copies', {}).catch(() => undefined);
    const now = all?.find((one) => one.id === id);
    if (all && !now) return;
    if (now && !now.busy) {
      say(saidOf(now));
      return;
    }
  }
}

/** Lets somebody choose a folder, also one on a computer, and copies things there. */
export function askWhereToCopy({ client, nodes, lead, leadOf, top }: { client: Client; nodes: readonly Entry[]; lead?: Lead; leadOf: (node: Entry) => Lead; top: string | undefined }): void {
  const [first] = nodes;
  if (!first) return;
  pickFolder({
    client, node: null, ...(lead && { lead }), leadOf, top, does: 'Copy here',
    title: `Copy ${nodes.length === 1 ? first.name : `${nodes.length} things`}`,
    onPick: (to) => {
      client.wire.run('copy', { from: nodes.map((one) => one.ref), to: to.ref }).then((one) => {
        say(`Copying to ${to.name}. It goes on if you leave.`);
        void follow(client, one.id);
      }, (e: unknown) => say(e instanceof Error ? e.message : 'That did not work'));
    },
  });
}
