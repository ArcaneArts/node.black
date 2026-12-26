// The order of things in a folder, and files that are still on their way.

import type { Entry, Moving, User } from '@node-black/client';
import { nodeOf, refOf } from '@node-black/client';
import { type Live, size, type Sort } from '@node-black/ui';

/** What a node takes up, with everything in it if that is known. A link takes up
 * nothing, and `0 B` reads as if it were empty. What is on another server takes up
 * nothing here either: a file says how long it is there, and nobody has added up a
 * folder. */
export const bytesOf = (node: Entry): number | null => (node.kind === 'link' ? null : node.away ? node.bytes : node.total ?? node.bytes);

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

/** Who changed something last, and when. What nobody did, node.black did. Of what
 * somebody did on another server only the time is known, and of a folder there not
 * even that. */
export function changeOf({ changed, changed_by: by, away, holds_nodes: holds }: Pick<Entry, 'changed' | 'changed_by' | 'away' | 'holds_nodes'>, ago: (at: number) => string): string {
  if (!changed) return '';
  if (away && !by?.user) return holds ? '' : ago(changed);
  return `${by?.user?.name ?? 'node.black'}, ${ago(changed)}`;
}

/** Whether there is something inside to look at, right where it is. Comments on
 * a file or messages in a channel are not: unfolding those shows nothing, or
 * files such as `about.json` that nobody put there. */
export const opens = (node: Entry): boolean => node.holds_nodes || node.kind === 'repository' || node.kind === 'inbox' || node.kind === 'form';

/** Something that is not on the server yet, as the row it will be. */
export function unmade(id: string, { name, kind, bytes = null, at = null }: { name: string; kind: string; bytes?: number | null; at?: number | null }, folder: Entry, me: User | undefined): Entry {
  return {
    ref: refOf(id), name, kind, holds_nodes: kind === 'folder', level: 'read', above: [...folder.above, { ref: folder.ref, name: folder.name }], rev: null, inside: null, bytes, hash: null, made: at, changed: at,
    changed_by: me ? { user: { id: me.id, name: me.name }, through: null, really: null } : null, limited: false, link: null, look: null, filled: kind === 'folder' ? false : null, trashed: null, away: null, total: bytes, facts: {},
  };
}

/** What is being made in a folder or sent to it. */
export function arriving(moving: readonly Moving[], folder: Entry, me: User | undefined): { node: Entry; live: Live | undefined }[] {
  return moving.flatMap((one) => {
    if (one.op !== 'create' || nodeOf(String(one.input.in)) !== nodeOf(folder.ref)) return [];
    const { name, kind } = one.input;
    const node = unmade(one.request, { name: String(name), kind: typeof kind === 'string' ? kind : 'file', bytes: one.bytes ?? null, at: one.at }, folder, me);
    const live: Live | undefined = one.waiting ? { tone: 'attention', text: 'Waiting to send' }
      : one.bytes === undefined ? undefined
      : { tone: 'moving', text: `Sending, ${size(Math.round(one.bytes * (one.progress ?? 0)))} of ${size(one.bytes)}`, progress: one.progress ?? 0 };
    return [{ node, live }];
  });
}
