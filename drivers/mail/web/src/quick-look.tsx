// The newest conversations of an inbox. Looking at them reads none of them, so
// nothing here opens a letter by itself.

import { go, type KindQuick, useAddress } from '@node-black/app';
import { useRecords } from '@node-black/client';
import { Ago, Browse, type Column, Loading, Nothing, QuickPage, type Thing, useWords } from '@node-black/ui';
import { Inbox } from 'lucide-react';
import { useCallback, useMemo } from 'react';
import { namesOf, type Talk, talkOf } from './model.ts';

const COLUMNS: readonly Column<Talk>[] = [
  { id: 'who', name: 'From', matters: 3, of: namesOf },
  { id: 'at', name: 'When', size: 'short', matters: 2, of: (one) => <Ago at={one.at} /> },
];

export default function InboxQuick({ node }: KindQuick) {
  const address = useAddress();
  const { ago } = useWords();
  const { records, loading, error } = useRecords(node.ref, { kind: 'thread', only: [{ field: 'inbox', is: 'there', value: null }], sort: [{ field: 'inbox', down: true }], limit: 60 });
  const talks = useMemo(() => records.map((one) => talkOf(node, one)), [records, node]);
  const draw = useCallback((one: Talk): Thing => ({ id: one.id, name: one.subject, fresh: one.unread > 0, note: `${namesOf(one)}, ${ago(one.at)}` }), [ago]);
  if (error) return <QuickPage><Nothing title="It cannot be shown right now">{error.message}</Nothing></QuickPage>;
  if (loading) return <QuickPage><Loading /></QuickPage>;
  if (talks.length === 0) return <QuickPage><Nothing icon={Inbox} title="Nothing in the inbox">What arrives shows up here.</Nothing></QuickPage>;
  return (
    <QuickPage>
      <Browse label="Newest mail" things={talks} draw={draw} columns={COLUMNS} onOpen={(one) => go(address(node, { at: { kind: 'record', type: 'thread', id: one.id } }))} />
    </QuickPage>
  );
}
