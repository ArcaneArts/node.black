// The page of a domain. Its records are what people come for. What it takes until
// the world finds it here, and what is known about buying it, are beside them.

import { go, type KindScreen, NodeScreen, useAddress, useRoute } from '@node-black/app';
import { type Entry, type NodeRecord, Problem, useAsk, useClient, useRecords } from '@node-black/client';
import { Act, type Action, type Acts, Browse, type Column, Find, Loading, Nothing, NotHere, say, Strip, Tabs, Text, type Thing } from '@node-black/ui';
import { Copy, Pencil, Plus, Power, Trash2 } from 'lucide-react';
import { useCallback, useMemo, useState } from 'react';
import { Details } from './details.tsx';
import { fits, type Hint, type Hints, inOrder, lasts, type Line, lineOf, seenOf, serverOf, shownValue, stepsLeft, text } from './model.ts';
import { askRecord } from './record.tsx';
import { Setup } from './setup.tsx';

type Side = 'records' | 'setup' | 'details';
const SIDES: readonly Side[] = ['records', 'setup', 'details'];

export default function DomainScreen({ node, at }: KindScreen) {
  const address = useAddress();
  const { query } = useRoute();
  const side = SIDES.find((one) => one === query.get('show')) ?? 'records';
  const { records: [domain], loading } = useRecords(node.ref, { kind: 'domain', limit: 1 });
  const { records } = useRecords(node.ref, { kind: 'record', limit: 1000 });
  const servers = useRecords(node.ref, { kind: 'server', limit: 100 }).records.map(serverOf);
  // Asked again when something in it changed, because that changes the answer.
  const changed = `${node.changed}-${records.length}-${servers.map((one) => one.ipv4 + one.ipv6).join()}`;
  const { data } = useAsk('call', useMemo(() => ({ ref: node.ref, action: 'hints', input: {} }), [node.ref, changed]));
  const said = data?.reply as Hints | undefined;
  const name = text(domain, 'name') || node.name;
  const can = node.level !== 'read';
  const from = text(domain, 'from');
  const not = () => (from ? `Fetched from ${from}` : can ? undefined : 'Needs Write');
  const add: Action<void> = { id: 'record.add', label: 'Add a record', icon: Plus, keys: 'N', not, does: () => askRecord(node, name) };
  const show = (to: Side) => go(address(node, { query: to === 'records' ? '' : `show=${to}` }));
  const left = said && domain && !from ? stepsLeft({ servers, answersAt: said.answers_at, seen: seenOf(domain), domain: name }) : [];
  if (at.kind === 'path') return <NodeScreen node={node} at={at}><NotHere name={at.path} /></NodeScreen>;
  return (
    <NodeScreen node={node} at={at} main={side === 'records' ? <Act main do={add} /> : undefined} room={side === 'records' ? 'normal' : 'reading'}
      strip={<>
        {from && text(domain, 'problem') && <Strip tone="trouble" title="It cannot be fetched.">{text(domain, 'problem')}</Strip>}
        {side !== 'setup' && left.length > 0 && <Strip title="The world does not ask this server yet." act={{ label: 'What to do', does: () => show('setup') }}>{left.length === 1 ? 'One step is left.' : `${left.length} steps are left.`}</Strip>}
      </>}
    >
      <Tabs label="Domain" at={side} onGo={show} tabs={[{ id: 'records', name: 'Records', count: records.length }, { id: 'setup', name: 'Name servers' }, { id: 'details', name: 'Details' }]} />
      {loading && !domain ? <Loading /> : side === 'setup' ? <Setup node={node} name={name} domain={domain} servers={servers} said={said} />
        : side === 'details' ? <Details node={node} domain={domain} />
        : <Records node={node} name={name} records={records} hints={said?.hints ?? []} add={add} from={from} />}
    </NodeScreen>
  );
}

const COLUMNS: readonly Column<Line>[] = [
  { id: 'type', name: 'Type', size: 'number', matters: 3, of: (one) => one.type },
  { id: 'value', name: 'Value', size: 'long', matters: 2, of: shownValue },
  { id: 'ttl', name: 'Kept for', size: 'number', matters: 1, of: (one) => (one.ttl === undefined ? '' : lasts(one.ttl)) },
];

function Records({ node, name, records, hints, add, from }: { node: Entry; name: string; records: readonly NodeRecord[]; hints: readonly Hint[]; add: Action<void>; from: string }) {
  const client = useClient();
  const [words, setWords] = useState('');
  const lines = useMemo(() => inOrder(records.map(lineOf)), [records]);
  const shown = useMemo(() => (words.trim() ? lines.filter((one) => fits(one, words.trim(), name)) : lines), [lines, words, name]);
  const by = useMemo(() => new Map(hints.flatMap((one) => (one.on ? [[one.on, one.why] as const] : []))), [hints]);
  const not = (one: Line) => { void one; return add.not?.(undefined); };
  const change = (one: Line, input: Record<string, unknown>, words: string) => { const it = client.do('call', { ref: node.ref, action: 'change', on: one.id, input }); say(words, it.undo); };
  const remove = (all: readonly Line[]) => {
    const [first, ...more] = all;
    if (!first) return;
    const it = client.do('call', { ref: node.ref, action: 'remove', on: first.id, input: more.length > 0 ? { also: more.map((one) => one.id) } : {} });
    say(more.length > 0 ? `${all.length} records removed` : `${first.name === '@' ? name : first.name} (${first.type}) removed`, it.undo);
  };
  const acts: Acts<Line> = [
    { id: 'record.change', label: 'Change', icon: Pencil, not, does: (one) => askRecord(node, name, one) },
    { id: 'record.copy', label: 'Copy the value', icon: Copy, does: (one) => { void navigator.clipboard.writeText(one.value).then(() => say('Copied'), () => say('The browser does not allow copying')); } },
    { id: 'record.on', label: 'Switched on', icon: Power, on: (one) => !one.off, not, does: (one) => change(one, { off: !one.off }, one.off ? 'Switched on' : 'Switched off. It is kept, and nobody sees it.') }, '-',
    { id: 'record.remove', label: 'Remove', icon: Trash2, keys: 'Backspace', not, does: (one) => remove([one]) },
  ];
  const many: Acts<readonly Line[]> = [{ id: 'records.remove', label: 'Remove', icon: Trash2, keys: 'Backspace', not: () => add.not?.(undefined), does: remove }];
  const draw = useCallback((one: Line): Thing => {
    const why = by.get(one.id);
    return {
      id: one.id, name: one.name === '@' ? name : one.name, dim: one.off,
      note: `${one.type} ${shownValue(one)}`,
      ...(one.off ? { live: { tone: 'quiet', text: 'Off' } } : why ? { live: { tone: 'trouble', text: why } } : one.note ? { live: { tone: 'quiet', text: one.note } } : {}),
    };
  }, [by, name]);
  if (lines.length === 0) {
    return from ? <Nothing title="Nothing has come over yet">{`It is fetched from ${from}.`}</Nothing>
      : <Nothing title="No records yet" act={add}>{`A record says what a name leads to, such as www.${name} to the address of a server.`}</Nothing>;
  }
  return (
    <>
      {from && <Text quiet>{`Fetched from ${from}. Change it there, and it changes here.`}</Text>}
      {lines.length > 12 && <Find label="Find a record" value={words} onFind={setWords}>{words.trim() ? `${shown.length} found` : ''}</Find>}
      {shown.length === 0 ? <Nothing title="Nothing fits" /> : <Browse label="Records" things={shown} draw={draw} columns={COLUMNS} acts={acts} many={many} swipe={{ left: 'record.remove' }} onOpen={(one) => { const why = not(one); if (why) say(why); else askRecord(node, name, one); }} />}
    </>
  );
}

/** What went wrong with a question to somebody outside, as a sentence. */
export const whyNot = (e: unknown): string => {
  const why = e instanceof Problem && e.wrong.error === 'bad_input' ? e.wrong.why : e instanceof Error ? e.message : String(e);
  return `${why.charAt(0).toUpperCase()}${why.slice(1).replace(/\.$/, '')}.`;
};
