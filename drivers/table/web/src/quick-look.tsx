// The rows of a table, to look at. It is the grid of its page, and nothing in it can
// be changed here.

import { go, type KindQuick, useAddress } from '@node-black/app';
import { count, Loading, Nothing, QuickPage, Status, useWidth, useWords } from '@node-black/ui';
import { useMemo, useRef } from 'react';
import { Grid } from './grid.tsx';
import { usePeople } from './people.ts';
import type { Names } from './say.ts';
import { Steps } from './undo.ts';
import { useLines, useRows, useTable } from './use-table.ts';

const nothing = () => {};

export default function TableQuick({ node }: KindQuick) {
  const address = useAddress();
  const words = useWords();
  const { table, fields, view, columns, loading, error } = useTable(node, undefined);
  const { store, looked, loading: waits, error: failed } = useRows(node.ref, loading ? undefined : view);
  const { lines, fold } = useLines(`${node.ref} quick`, looked, false);
  const people = usePeople(node);
  const names = useMemo((): Names => ({ person: people.nameOf, title: (ref) => store.titles.get(ref), words }), [people, store, words, looked]);
  const steps = useRef(new Steps()).current;
  const phone = useWidth() === 'phone';
  const wrong = error ?? failed;
  if (wrong) return <QuickPage><Nothing title="It cannot be shown right now">{wrong}</Nothing></QuickPage>;
  if (loading || waits) return <QuickPage><Loading /></QuickPage>;
  if ((looked?.count ?? 0) === 0) return <QuickPage><Nothing title="No rows yet" /></QuickPage>;
  return (
    <QuickPage room="full" tools={<Status live={{ tone: 'quiet', text: count(looked?.count ?? 0, 'row') }} />}>
      <Grid
        label={node.name} table={table} columns={columns} frozen={phone ? 1 : Number(view?.fields.frozen ?? 1)} height={34} lines={lines} store={store} names={names} steps={steps} people={people.ids} now={people.now} may={false}
        grouped={fields.find((one) => one.id === view?.fields.group)} onOpen={(id) => go(address(node, { query: `row=${encodeURIComponent(id)}` }))} onFold={fold} onColumn={nothing} onRows={nothing} onRemove={nothing} onWidth={nothing} onOrder={nothing} onInsert={() => undefined} adds={() => null}
      />
    </QuickPage>
  );
}
