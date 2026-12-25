// Finding a place for a step: any node, and not only a folder.

import type { Client, Entry } from '@node-black/client';
import { type Lead, PickPlace, type PlaceToPick, show } from '@node-black/ui';

/** Opens the picker. Everything that can be opened can be gone into, and what one
 * stands in is picked. `fits` says why something is no use here. */
export function pickNode({ client, leadOf, top, title, does, fits, onPick }: {
  client: Client;
  leadOf: (node: Entry) => Lead;
  top: string | undefined;
  title: string;
  does: string;
  fits: (node: Entry) => string | undefined;
  onPick: (node: Entry) => void;
}): void {
  const seen = new Map<string, Entry>();
  const placeOf = (one: Entry): PlaceToPick => {
    seen.set(one.ref, one);
    return { id: one.ref, name: one.name, holds: one.level !== null, not: one.level === null ? 'No access' : fits(one), ...leadOf(one) };
  };
  void (async () => {
    if (!top) return;
    const first = await client.ask('get', { ref: top });
    show((close) => (
      <PickPlace
        title={title} does={does} start={[placeOf(first)]} onClose={close}
        // Inside a table or an inbox there is nothing to go to.
        inside={async (id) => (seen.get(id)?.holds_nodes ? (await client.ask('list', { ref: id, limit: 1000 })).items.map(placeOf) : [])}
        onPick={({ id }) => {
          const node = seen.get(id);
          if (node) onPick(node);
        }}
      />
    ));
  })().catch(() => {});
}
