// Finding a place in the tree: the picker for a folder, and typing a path.

import type { Client, Entry } from '@node-black/client';
import { type Lead, PickPlace, type PlaceToPick, show, type Suggested } from '@node-black/ui';
import { toPath } from './route.ts';

export interface PickFolder {
  client: Client;
  /** What is being moved, or null when something new needs a place. */
  node: Entry | null;
  lead?: Lead;
  leadOf: (node: Entry) => Lead;
  /** Where to begin if the node has no folder. */
  top: string | undefined;
  title?: string;
  does?: string;
  /** Nothing is put there, so being able to read it is enough. */
  reads?: boolean;
  onPick: (folder: Entry) => void;
}

/** Whether it is a computer that somebody may use. What it gives is in it. */
const givesFiles = (node: Entry): boolean => node.kind === 'computer' && (node.level === 'write' || node.level === 'admin');

/** Why something cannot go in a folder. */
function whyNot(to: Entry, node: Entry | null, reads: boolean): string | undefined {
  if (to.level === null) return 'No access';
  if (node && to.ref === node.ref) return 'Moving this';
  if (node && to.above.some((one) => one.ref === node.ref)) return 'Cannot go inside itself';
  if (givesFiles(to)) return 'Pick a folder on it';
  if (!to.holds_nodes) return to.bytes === null ? 'Not a folder' : 'A file';
  if (to.facts.only_look === true && !reads) return 'Only to look at';
  if (to.level === 'read' && !reads) return 'Needs Write';
  if (node && node.above.at(-1)?.ref === to.ref) return 'It is here now';
  return undefined;
}

/** Opens the picker for a folder. */
export function pickFolder({ client, node, lead, leadOf, top, title, does = 'Move here', reads = false, onPick }: PickFolder): void {
  const seen = new Map<string, Entry>();
  const placeOf = (one: Entry): PlaceToPick => {
    seen.set(one.ref, one);
    return { id: one.ref, name: one.name, holds: one.holds_nodes || givesFiles(one), not: whyNot(one, node, reads), ...leadOf(one) };
  };
  void (async () => {
    const here = node?.above.at(-1)?.ref ?? top;
    if (!here) return;
    const folder = await client.ask('get', { ref: here });
    const way = await Promise.all(folder.above.map((one) => client.ask('get', { ref: one.ref })));
    show((close) => (
      <PickPlace
        title={title ?? `Move ${node?.name ?? 'it'}`} {...(lead && { lead })} does={does}
        start={[...way, folder].map(placeOf)}
        inside={async (id) => (await client.ask('list', { ref: id })).items.filter((one) => one.kind !== 'user').map(placeOf)}
        onPick={({ id }) => {
          const to = seen.get(id);
          if (to) onPick(to);
        }}
        onClose={close}
      />
    ));
  })().catch(() => {});
}

/** What could come next while somebody types a path. */
export const suggestIn = (client: Client) => async (typed: string): Promise<readonly Suggested[]> => {
  const cut = typed.lastIndexOf('/');
  const folder = typed.slice(0, cut) || '/';
  const start = typed.slice(cut + 1).toLowerCase();
  const suggested = (one: Entry): Suggested => {
    const path = `${folder === '/' ? '' : folder}/${one.name}`;
    return { path: `${path}${one.holds_nodes ? '/' : ''}`, name: one.name, to: toPath(path) };
  };
  if (typed === '/' || start === '') {
    const [self, all] = await Promise.all([client.ask('get', { ref: folder }), client.ask('list', { ref: folder, limit: 50 }).catch(() => ({ items: [] }))]);
    return [{ path: typed, name: self.name, to: toPath(folder) }, ...all.items.filter((one) => one.level !== null).map(suggested)];
  }
  const { items } = await client.ask('list', { ref: folder, limit: 1000 });
  return items.filter((one) => one.level !== null && one.name.toLowerCase().startsWith(start)).map(suggested);
};
