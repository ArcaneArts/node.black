// What is in an archive. It is listed like a folder, and a file in it opens
// like any other, without unpacking anything.

import { type AddressOf, go, quickNode, useAddress, useKinds } from '@node-black/app';
import { type Entry, partOf, useAsk, useClient, useInside } from '@node-black/client';
import { Ago, Browse, type Column, Loading, Nothing, size, type Sort, Strip, type Thing, useWords } from '@node-black/ui';
import { type ReactNode, useCallback, useEffect, useMemo, useState } from 'react';
import { whyNot } from './reading.tsx';
import { smallOf } from './what.ts';

const COLUMNS: readonly Column<Entry>[] = [
  { id: 'changed', name: 'Changed', sorts: true, matters: 1, of: (one) => one.changed !== null && <Ago at={one.changed} /> },
  { id: 'bytes', name: 'Size', size: 'number', sorts: true, matters: 2, of: (one) => (one.bytes === null ? '' : size(one.bytes)) },
];

/** Whether the server left something out, because there is too much of it or a
 * path in it never ends. */
function useCut(folder: string): boolean {
  const top = folder.endsWith('/inside') ? folder.slice(0, -'/inside'.length) : null;
  const { data } = useAsk('read', top === null ? null : { ref: `${top}/about.json` });
  return useMemo(() => {
    try {
      return (JSON.parse(data?.text ?? '{}') as { archive?: { cut?: boolean } }).archive?.cut === true;
    } catch {
      return false;
    }
  }, [data?.text]);
}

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
  const { ago } = useWords();
  const { leadOf } = useKinds();
  const { items, loading, more, bringMore, error } = useInside(folder);
  const cut = useCut(folder);
  const [sort, setSort] = useState<Sort>({ by: 'name', down: false });
  // It comes by name. For any other order all of it has to be here.
  const other = sort.by !== 'name' || sort.down;
  useEffect(() => { if (other && more && !loading) bringMore(); }, [other, more, loading, items.length]);
  const things = useMemo(() => {
    if (!other) return items;
    const by = (one: Entry) => (sort.by === 'bytes' ? one.bytes : one.changed) ?? -1;
    const sorted = sort.by === 'name' ? items : items.toSorted((a, b) => by(a) - by(b));
    return sort.down ? sorted.toReversed() : sorted;
  }, [items, other, sort]);
  const draw = useCallback((one: Entry): Thing => {
    const of: AddressOf = ({ below } = {}) => client.wire.address({ ref: below ? `${one.ref}/${below}` : one.ref });
    // The server makes small copies of these as well.
    const picture = one.holds_nodes ? undefined : smallOf({ name: one.name, rev: 0 }, of);
    const note = [one.changed !== null && ago(one.changed), one.bytes !== null && size(one.bytes)].filter(Boolean).join(' · ');
    return { ...(picture ? { picture } : leadOf(one)), id: one.ref, name: one.name, holds: one.holds_nodes, note: note || undefined };
  }, [client, leadOf, ago]);
  if (error) return not(whyNot(error));
  if (loading) return <Loading />;
  if (items.length === 0) return <Nothing title="Nothing in it">This archive is empty.</Nothing>;
  return (
    <>
      {cut && <Strip>Not everything in this archive is listed here. Download it to get the rest.</Strip>}
      <Browse label="In this archive" quick={quickNode} things={things} draw={draw} columns={COLUMNS} sort={sort} onSort={setSort} onOpen={(one) => go(address(holder, { at: partOf(one.ref) }))} {...(more && { onEnd: bringMore })} />
    </>
  );
}
