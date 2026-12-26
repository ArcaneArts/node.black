// The Tables app: what is mine to do, wherever it is, and below that every
// table somebody can open.

import { actsOn, type AppScreen, go, quickNode, replace, toApp, useAddress, useKinds, useNodeActs, useOfflineStrip, useRoute, useSetup, withQuery } from '@node-black/app';
import { type Entry, nodeOf, partOf, refOf, useAskAll, useClient, useList, useNode } from '@node-black/client';
import { type Action, ActMenu, type Acts, Canvas, List, Loading, NotHere, Nothing, openMenu, type Row, say, Screen, Section, useWidth, useWords } from '@node-black/ui';
import { ArrowRight, CircleCheck, Plus, Table2 } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import { setCells } from './change.ts';
import { ListLine } from './list-view.tsx';
import { newTable, newTask } from './make.tsx';
import { askMine, type Mine, mineIn, sorted, WHENS } from './mine.ts';
import { type Field, type Looked, readField } from './model.ts';
import TableScreen from './screen.tsx';
import './table.css';

/** Tables that are asked for my tasks. More would be slow to ask one by one. */
const MOST = 60;

const HOME = { to: toApp('tables'), name: 'Tables' };

export default function TablesApp({ open }: AppScreen) {
  return open ? <One open={open} /> : <All />;
}

/** One table. In the tree it has an address of its own. */
function One({ open }: { open: string }) {
  const { data: node, error } = useNode(refOf(nodeOf(open)));
  if (error) return <Screen title="Tables" back={HOME}><NotHere name="This table" /></Screen>;
  if (!node) return <Screen title="Tables" back={HOME}><Loading /></Screen>;
  return <TableScreen key={node.ref} node={node} at={partOf(open)} title={node.name} back={HOME} />;
}

function All() {
  const client = useClient();
  const words = useWords();
  const address = useAddress();
  const strip = useOfflineStrip();
  const { query } = useRoute();
  const phone = useWidth() === 'phone';
  const { items: found, loading } = useList('find', { kind: 'table' });
  const tables = useMemo(() => found.filter((one) => one.trashed === null).toSorted((a, b) => (b.changed ?? 0) - (a.changed ?? 0)), [found]);
  const { data: home } = useNode(`node:${client.me}`);

  const some = useMemo(() => tables.slice(0, MOST), [tables]);
  const kept = useAskAll('query', some.map((one) => ({ ref: one.ref, query: { kind: 'field', sort: [{ field: 'pos' }] } })));
  const asked = useMemo(() => some.flatMap((table, i) => {
    const fields = (kept[i]?.data?.items ?? []).map((one) => readField(one)).filter((one) => !one.removed);
    const input = askMine(fields);
    return input ? [{ table, fields, input }] : [];
  }), [some, kept]);
  const looks = useAskAll('call', asked.map(({ table, input }) => ({ ref: table.ref, action: 'look', input })));
  /** Ticked off here a moment ago, and still on its way out of the answers. */
  const [gone, setGone] = useState<ReadonlySet<string>>(new Set());
  const now = client.now();
  const parts = useMemo(() => sorted(asked.flatMap(({ table, fields }, i) => { const looked = looks[i]?.data?.reply as Looked | undefined; return looked ? mineIn(table.ref, looked, fields, words, now) : []; }).filter((one) => !gone.has(one.id))), [asked, looks, words, gone, Math.floor(now / 60_000)]);
  const waits = loading || kept.some((one) => one.loading && !one.data) || looks.some((one) => one.loading && !one.data);

  const tick = (one: Mine) => {
    const it = asked.find(({ table }) => table.ref === one.table);
    const status = it?.fields.find((each) => each.type === 'status');
    const to = status?.options.find((each) => each.group === 'done');
    if (!it || !status || !to) return;
    setGone((was) => new Set([...was, one.id]));
    const back = () => setGone((was) => new Set([...was].filter((id) => id !== one.id)));
    const did = setCells({ client, ref: one.table, status }, [{ row: one.row.id, field: status, value: to.id }]);
    did.done.catch(back);
    say(`${one.name} is done`, () => { did.undo(); back(); });
  };
  const nameOf = (ref: string) => tables.find((one) => one.ref === ref)?.name ?? '';
  const show = (one: Mine) => { const table = tables.find((each) => each.ref === one.table); if (table) go(address(table, { at: { kind: 'record', type: 'row', id: one.row.id } })); };
  const mayIn = (one: Mine) => { const level = tables.find((each) => each.ref === one.table)?.level; return level === 'write' || level === 'admin'; };
  const acts: Acts<Mine> = [
    { id: 'mine.done', label: 'Done', icon: CircleCheck, not: (one) => (mayIn(one) ? undefined : 'Needs Write'), does: tick },
    { id: 'mine.table', label: 'Go to the table', icon: ArrowRight, does: (one) => { const table = tables.find((each) => each.ref === one.table); if (table) go(address(table)); } },
  ];
  // Lists somebody can add a task to, the one that changed last first. Those that
  // know days come before the others, because people type "tomorrow".
  const knowsDays = (fields: readonly Field[]) => fields.some((one) => one.type === 'date');
  const lists = asked.filter(({ table }) => table.level === 'write' || table.level === 'admin').toSorted((a, b) => Number(knowsDays(b.fields)) - Number(knowsDays(a.fields))).map(({ table }) => table);
  const toMake: Action = { id: 'tables.new', label: 'New table', icon: Table2, does: () => { if (home) newTable(home); } };
  const toAdd: Action = { id: 'tables.task', label: 'New task', icon: Plus, keys: 'N', not: () => (lists.length === 0 ? 'Needs a list of tasks' : undefined), does: () => newTask(lists) };
  // From the icon of the app: a task, or a table if there is no list yet.
  const isNew = query.has('new') && !waits && home !== undefined;
  useEffect(() => {
    if (!isNew) return;
    replace(withQuery(query, { new: null }));
    if (lists.length > 0) newTask(lists); else if (home) newTable(home);
  }, [isNew]);
  // In an app of its own, holding a table offers what the tree would.
  const { only } = useSetup();
  const nodeActs = useNodeActs();
  const { lookOf } = useKinds();
  const rowActs = only ? actsOn(nodeActs.filter((one) => one === '-' || one.id !== 'node.open'), (row: Row & { node: Entry }) => row.node) : [];
  const path = (one: Entry) => one.above.slice(1).map((each) => each.name).join(' / ') || one.above[0]?.name;
  return (
    <Screen title="Tables" room="reading" strip={strip} acts={[toAdd, toMake]} main={<ActMenu main label="New" icon={Plus} about="New" acts={[toAdd, toMake]} on={undefined} />}>
      {waits && parts.length === 0 && tables.length === 0 ? <Loading /> : tables.length === 0 ? (
        <Nothing title="No tables yet" {...(home && { act: { label: 'Make one', icon: Plus, does: () => newTable(home) } })}>Tasks, bugs, contacts, or whatever else has rows.</Nothing>
      ) : (
        <>
          {parts.length === 0 && !waits && <Section title="Yours to do"><Nothing title="Nothing is waiting for you">Tasks that have your name in any table show up here.</Nothing></Section>}
          {parts.map(({ when, tasks }) => (
            <Section key={when} title={when === parts[0]?.when ? `Yours to do: ${WHENS[when].toLowerCase()}` : WHENS[when]}>
              <Canvas reason="Lines that are ticked off, the same as in the list of a table" label={WHENS[when]}>
                <div className="tb-mine" role="list" aria-label={WHENS[when]}>
                  {tasks.map((one) => (
                    <ListLine
                      key={one.id} id={one.row.id} depth={0} has={0} open={false} row={one.row} small={when === 'today' && one.at !== null && !one.small.when?.includes(',') ? { ...one.small, when: undefined } : one.small} about={nameOf(one.table)} style={{ height: phone ? 58 : 42 }} first ticks may={mayIn(one)} phone={phone}
                      onTick={() => tick(one)} onOpen={() => show(one)} onFold={() => {}} onRows={(_, at) => openMenu({ at, about: one.name, acts, on: one })}
                    />
                  ))}
                </div>
              </Canvas>
            </Section>
          ))}
          <Section title="Tables">
            <List label="Tables" quick={({ node }) => quickNode(node)} acts={rowActs} rows={tables.map((one) => ({ node: one, id: one.ref, name: one.name, icon: Table2, ...lookOf(one), note: path(one), to: address(one) }))} />
          </Section>
        </>
      )}
    </Screen>
  );
}
