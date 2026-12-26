// The letters in a mailbox that is a file. It is listed page by page, however
// long it is, and each letter opens like one that is a file of its own.

import { go, quickNode, useAddress } from '@node-black/app';
import { type Entry, partOf, useInside } from '@node-black/client';
import { Ago, Browse, type Column, Loading, Nothing, type Thing } from '@node-black/ui';
import { Mail } from 'lucide-react';
import type { ReactNode } from 'react';
import { whyNot } from './reading.tsx';

const said = (one: Entry, fact: string): string => (typeof one.facts[fact] === 'string' ? one.facts[fact] : '');
const COLUMNS: readonly Column<Entry>[] = [
  { id: 'from', name: 'From', matters: 2, of: (one) => said(one, 'from') },
  { id: 'at', name: 'Sent', size: 'short', matters: 1, of: (one) => one.changed !== null && <Ago at={one.changed} /> },
];
const draw = (one: Entry): Thing => ({ id: one.ref, name: said(one, 'subject') || 'No subject', icon: Mail, note: <>{said(one, 'from')}{one.changed !== null && <>, <Ago at={one.changed} /></>}</> });

export function Mailbox({ holder, node, not }: {
  /** What is stored, if the mailbox is in something else. */
  holder: Entry;
  node: Entry;
  not: (why: string) => ReactNode;
}) {
  const address = useAddress();
  const { items, loading, more, bringMore, error } = useInside(`${node.ref}/mails`);
  if (error) return not(whyNot(error));
  if (loading) return <Loading />;
  if (items.length === 0) return <Nothing title="No letters in it">This mailbox is empty.</Nothing>;
  return <Browse label="Letters in this mailbox" quick={quickNode} things={items} draw={draw} columns={COLUMNS} onOpen={(one) => go(address(holder, { at: partOf(one.ref) }))} {...(more && { onEnd: bringMore })} />;
}
