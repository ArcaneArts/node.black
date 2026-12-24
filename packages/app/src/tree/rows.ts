// The order of things in a folder, and files that are still on their way.

import type { Entry, Moving } from '@node-black/client';
import { nodeOf } from '@node-black/client';
import { type Live, size, type Sort } from '@node-black/ui';

/** What a node takes up, with everything in it if that is known. */
export const bytesOf = (node: Entry): number | null => (node as Entry & { total?: number | null }).total ?? node.bytes;

const names = new Intl.Collator('en', { numeric: true, sensitivity: 'base' });

/** Folders first, and what cannot be opened last. The server sorts by name
 * alone, so this needs the whole list. */
export function sorted(all: readonly Entry[], { by, down }: Sort): Entry[] {
  const flip = down ? -1 : 1;
  return all.toSorted((a, b) => {
    const closed = Number(a.level === null) - Number(b.level === null);
    if (closed) return closed;
    if (by === 'at') return flip * ((a.changed ?? 0) - (b.changed ?? 0));
    if (by === 'bytes') return flip * ((bytesOf(a) ?? 0) - (bytesOf(b) ?? 0));
    return Number(opens(b)) - Number(opens(a)) || flip * names.compare(a.name, b.name);
  });
}

/** Whether there is something inside to look at, right where it is. */
export const opens = (node: Entry): boolean => node.holds_nodes || node.inside !== null || node.kind === 'repository' || node.kind === 'inbox';

/** A file that is being sent, as the row it will be. */
export function arriving(moving: readonly Moving[], folder: Entry, me: string): { node: Entry; live: Live }[] {
  return moving.flatMap((one) => {
    if (one.op !== 'create' || one.bytes === undefined || nodeOf(String(one.input.in)) !== nodeOf(folder.ref)) return [];
    const node: Entry = {
      ref: `node:${one.request}`, name: String(one.input.name), kind: 'file', holds_nodes: false, level: 'read', above: [...folder.above, { ref: folder.ref, name: folder.name }], rev: null, inside: null, bytes: one.bytes, hash: null, total: null, made: one.at, changed: one.at,
      changed_by: { user: { id: me, name: '', avatar: false }, through: null, really: null }, limited: false, link: null, trashed: null, facts: {},
    };
    const live: Live = one.waiting ? { tone: 'attention', text: 'Waiting to send' } : { tone: 'moving', text: `Sending, ${size(Math.round(one.bytes * (one.progress ?? 0)))} of ${size(one.bytes)}`, progress: one.progress ?? 0 };
    return [{ node, live }];
  });
}
