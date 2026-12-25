// What is in an archive. It is listed like a folder, and a file in it opens
// like any other, without unpacking anything.

import { type AddressOf, go, useAddress, useKinds } from '@node-black/app';
import { type Entry, partOf, useClient, useInside } from '@node-black/client';
import { Browse, type Column, Loading, Nothing, size, type Thing } from '@node-black/ui';
import { type ReactNode, useCallback } from 'react';
import { whyNot } from './reading.tsx';
import { smallOf } from './what.ts';

const COLUMNS: readonly Column<Entry>[] = [{ id: 'bytes', name: 'Size', size: 'number', of: (one) => (one.bytes === null ? '' : size(one.bytes)) }];

export function Inside({ holder, folder, not }: {
  /** The archive, as it is stored. */
  holder: Entry;
  /** The ref of a folder in it. */
  folder: string;
  /** What to show if it cannot be opened. */
  not: (why: string) => ReactNode;
}) {
  const client = useClient();
  const address = useAddress();
  const { leadOf } = useKinds();
  const { items, loading, more, bringMore, error } = useInside(folder);
  const draw = useCallback((one: Entry): Thing => {
    const of: AddressOf = ({ below } = {}) => client.wire.address({ ref: below ? `${one.ref}/${below}` : one.ref });
    // The server makes small copies of these as well.
    const picture = one.holds_nodes ? undefined : smallOf({ name: one.name, rev: 0 }, of);
    return { ...(picture ? { picture } : leadOf(one)), id: one.ref, name: one.name, holds: one.holds_nodes, note: one.bytes === null ? undefined : size(one.bytes) };
  }, [client, leadOf]);
  if (error) return not(whyNot(error));
  if (loading) return <Loading />;
  if (items.length === 0) return <Nothing title="Nothing in it">This archive is empty.</Nothing>;
  return <Browse label="In this archive" things={items} draw={draw} columns={COLUMNS} onOpen={(one) => go(address(holder, { at: partOf(one.ref) }))} {...(more && { onEnd: bringMore })} />;
}
