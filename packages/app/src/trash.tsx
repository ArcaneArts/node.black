// What was thrown away, and the way back. Nothing asks "are you sure", so this
// is where a mistake from last week is put right.

import { type Entry, useClient, useGoing, useList } from '@node-black/client';
import { Act, ActRow, type Acts, Browse, type Column, Dialog, Loading, Nothing, say, Screen, show, size, Text, type Thing, useWords } from '@node-black/ui';
import { ArrowRight, Trash2, Undo2 } from 'lucide-react';
import { useCallback, useMemo } from 'react';
import { useOfflineStrip } from './node-screen.tsx';
import { go, toRef, useRoute } from './route.ts';
import { NodeQuick } from './quick/node-quick.tsx';
import { useKinds } from './setup.tsx';
import { bytesOf } from './tree/rows.ts';

/** Where it goes back to. */
export const cameFrom = (node: Entry): string => {
  const folder = node.above.at(-1);
  return folder ? folder.name : 'a folder you cannot open';
};

const ALL = { label: 'Everything in the trash', does: () => go('/trash?all') };

export function Trash() {
  const client = useClient();
  const { leadOf, own } = useKinds();
  // An app for one job has what belongs to it, and the rest is one press away.
  const only = useRoute().query.has('all') ? undefined : own;
  const { online } = useGoing();
  const { ago, heading } = useWords();
  const { items, more, bringMore, loading } = useList('list_trash', { limit: 100, ...(only && { kinds: only }) });

  const back = useCallback((all: readonly Entry[]) => {
    const [first] = all;
    if (!first) return;
    const its = all.map((one) => client.do('restore', { ref: one.ref }, all.length === 1 ? { onDone: (now) => say(`${now.name} is back in ${cameFrom(now)}`, its[0]?.undo) } : {}));
    if (all.length > 1) say(`${all.length} things are back where they were`, () => { for (const it of its) it.undo(); });
  }, [client]);

  const who = useCallback((one: Entry) => (one.trashed ? `${one.trashed.by.user?.name ?? (one.away ? 'On the other server' : 'node.black')}, ${ago(one.trashed.at)}` : ''), [ago]);
  const draw = useCallback((one: Entry): Thing => ({ id: one.ref, name: one.name, ...leadOf(one), note: `From ${cameFrom(one)} · ${who(one)}` }), [leadOf, who]);
  const columns = useMemo((): Column<Entry>[] => [
    { id: 'from', name: 'Was in', size: 'long', matters: 9, of: cameFrom },
    { id: 'by', name: 'Thrown away', matters: 7, of: who },
    { id: 'bytes', name: 'Size', size: 'number', matters: 3, of: (one) => size(bytesOf(one) ?? 0) },
  ], [who]);
  const acts = useMemo((): Acts<Entry> => [
    { id: 'trash.open', label: 'Open', icon: ArrowRight, keys: 'Enter', does: (on) => go(toRef(on.ref)) },
    { id: 'trash.back', label: 'Put back', icon: Undo2, does: (on) => back([on]) },
    '-',
    {
      id: 'trash.delete', label: 'Delete for good', icon: Trash2, not: (on) => (!online ? 'Needs a connection' : on.level === 'admin' ? undefined : 'Needs Admin'),
      does: (on) => { show((close) => <ForGood node={on} onClose={close} />); },
    },
  ], [back, online]);

  return (
    <Screen title="Trash" strip={useOfflineStrip()}>
      {loading ? <Loading /> : items.length === 0 ? <Nothing title="The trash is empty" icon={Trash2} {...(only && { act: ALL })}>What you or others throw away waits here until somebody puts it back.</Nothing> : (
        <Browse
          label="Trash" quick={(one) => <NodeQuick node={one} acts={acts} />} things={items} draw={draw} columns={columns} acts={acts} group={(one) => heading(one.trashed?.at ?? 0)}
          many={[{ id: 'trash.back-all', label: 'Put back', does: back }]}
          onOpen={(one) => go(toRef(one.ref))} onEnd={() => { if (more) bringMore(); }} swipe={{ right: 'trash.back' }}
        />
      )}
      {only && items.length > 0 && !more && <ActRow><Act plain do={ALL} /></ActRow>}
    </Screen>
  );
}

/** The one thing in here that cannot be taken back, so it says so first. */
export function ForGood({ node, onClose }: { node: Entry; onClose: () => void }) {
  const client = useClient();
  return (
    <Dialog title={`Delete ${node.name} for good?`} onClose={onClose}>
      <Text>{node.holds_nodes ? 'Everything in it goes too, with all versions and comments.' : 'All of its versions and comments go too.'} {node.away ? 'It is removed from the other server as well. ' : ''}This is the only thing here that cannot be taken back.</Text>
      <ActRow>
        <Act main do={{ label: 'Delete for good', icon: Trash2, does: () => { client.do('delete', { ref: node.ref }, { onDone: () => say(`${node.name} is gone`) }); onClose(); } }} />
        <Act do={{ label: 'Keep it', does: onClose }} />
      </ActRow>
    </Dialog>
  );
}
