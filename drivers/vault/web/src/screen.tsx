// The page of a vault. Locked, it shows its name. Open, it is a list with one
// entry beside it, and one with only variables looks like the page of a `.env`
// file.

import { go, type KindScreen, Lately, NodeComments, NodeScreen, replace, useAddress, useRoute, useSetup, WhoHas } from '@node-black/app';
import { type Entry as Node, useClient } from '@node-black/client';
import { Act, ActMenu, ActRow, type Acts, Browse, count, type Cover, Covered, Dialog, type Field, Find, Form, Loading, Nothing, say, show, Split, Text, type Thing, useUnseen, useWidth } from '@node-black/ui';
import { Copy, Download, Eye, FileKey, Fingerprint, Import, KeyRound, Lock, LockOpen, MessageSquare, Pencil, Plus, StickyNote, Timer, Trash2, Type, Variable } from 'lucide-react';
import { useCallback, useEffect, useMemo, useState, useSyncExternalStore } from 'react';
import { about, fits, inOrder, NAMES, sectionOf, type Sort } from './entries.ts';
import { EntryPage } from './entry.tsx';
import { askEntry } from './forms.tsx';
import { Asks, askToKeepFile, NoKey, useDay, Waiting } from './keys-page.tsx';
import { askLog } from './log.tsx';
import { WITHIN, within } from './make.tsx';
import { askBring, askExport, copyVariables } from './moving.tsx';
import { type Item, type Open, Session, whyNot } from './session.ts';

const ICONS: Readonly<Record<Sort, typeof KeyRound>> = { login: KeyRound, passkey: Fingerprint, note: StickyNote, variable: Variable };
/** With more variables than this there is a field to find one. */
const MANY = 10;

function useSession(node: Node): Session {
  const client = useClient();
  const { auth } = useSetup();
  const session = useMemo(() => new Session(client, auth, node.ref), [client, auth, node.ref]);
  useEffect(() => {
    // Opens by itself if they showed who they are a moment ago, or if it does not
    // ask. Otherwise it waits for a press, which passkeys need anyway.
    void session.open(false);
    return () => session.end();
  }, [session]);
  // Somebody changed something in it.
  useEffect(() => { void session.look(); }, [session, node.inside]);
  return session;
}

/** Nothing of it is on the screen while nobody looks, or while a phone shows its
 * apps beside each other. */
function useCovered(on: boolean): boolean {
  const [covered, setCovered] = useState(false);
  useUnseen(() => setCovered(true), on);
  useEffect(() => {
    if (!covered) return;
    const back = () => { if (document.visibilityState === 'visible') setCovered(false); };
    document.addEventListener('visibilitychange', back);
    addEventListener('focus', back);
    addEventListener('pageshow', back);
    return () => { document.removeEventListener('visibilitychange', back); removeEventListener('focus', back); removeEventListener('pageshow', back); };
  }, [covered]);
  return covered;
}

export default function VaultScreen({ node, at }: KindScreen) {
  const session = useSession(node);
  const state = useSyncExternalStore(session.subscribe, session.get);
  const covered = useCovered(state.at === 'open');
  const { query } = useRoute();
  const address = useAddress();
  const day = useDay();
  const width = useWidth();
  const can = !node.trashed && (node.level === 'write' || node.level === 'admin');
  const not = can ? undefined : node.trashed ? 'It is in the trash' : 'Needs Write';
  const isOpen = state.at === 'open' && !covered;
  const items = useMemo(() => (state.at === 'open' ? inOrder(state.items) : []), [state]);
  const sections = useMemo(() => [...new Set(items.flatMap((one) => (one.seen.section ? [one.seen.section] : [])))], [items]);
  const onlyVariables = items.length > 0 && items.every((one) => one.seen.sort === 'variable');
  const chosen = query.get('entry');
  const choose = (id: string | null) => go(address(node, { query: id ? `entry=${encodeURIComponent(id)}` : '' }));

  // Right after it was made.
  const isNew = query.has('new');
  useEffect(() => {
    if (!isNew || state.at !== 'open' || !state.sealed) return;
    replace(address(node));
    askToKeepFile(session, node.name, day, true);
  }, [isNew, state.at]);

  const remove = (gone: readonly Item[]) => {
    session.remove(gone.map((one) => one.id)).then((undo) => {
      if (!undo) return;
      if (gone.some((one) => one.id === chosen)) choose(null);
      say(gone.length === 1 ? `${gone[0]?.seen.title} removed` : `${gone.length} removed`, undo);
    }, (e: unknown) => say(whyNot(e)));
  };
  const add = (sort: Sort) => ({ id: `vault.add_${sort}`, label: NAMES[sort].one, icon: ICONS[sort], not: () => not, does: () => askEntry(session, sort, sections) });
  const adds: Acts<Node> = [add('login'), add('variable'), add('note'), '-', { id: 'vault.bring', label: 'From another program', icon: Import, not: () => not, does: () => askBring(session) }];
  const acts: Acts<Node> = isOpen ? [
    { id: 'vault.lock', label: 'Lock it now', icon: Lock, fits: () => state.asks, does: () => session.lockNow() },
    { id: 'vault.export', label: 'Export', icon: Download, not: () => (items.length === 0 ? 'There is nothing in it' : undefined), does: () => askExport(session, node.name, items.map((one) => ({ id: one.id, sort: one.seen.sort })), true) },
    { id: 'vault.rules', label: 'How it asks', icon: Timer, not: () => (node.level === 'admin' ? undefined : 'Needs Admin'), does: () => askRules(session, state) },
    { id: 'vault.log', label: 'Who looked', icon: Eye, not: () => (node.level === 'admin' ? undefined : 'Needs Admin'), does: () => askLog(session, node.ref, items) },
    { id: 'vault.file', label: 'A file that opens it', icon: FileKey, fits: () => state.sealed !== undefined, not: () => not, does: () => askToKeepFile(session, node.name, day, false) },
  ] : [];

  const one = isOpen && !onlyVariables ? items.find((it) => it.id === chosen && it.seen.sort !== 'variable') : undefined;
  // By the first of them, because the address goes to the server and stays in the
  // browser, and what a section is called may be nobody's business.
  const first = isOpen && !onlyVariables ? items.find((it) => it.id === chosen && it.seen.sort === 'variable') : undefined;
  const group = first ? items.filter((it) => it.seen.sort === 'variable' && sectionOf(it.seen) === sectionOf(first.seen)) : [];
  const split = isOpen && items.length > 0 && !onlyVariables;
  const phone = width === 'phone';
  return (
    <NodeScreen
      node={node} at={at} acts={acts} room={split ? 'full' : 'normal'}
      {...(split && phone && (one || group.length > 0) && { title: node.name, back: { to: address(node), name: node.name } })}
      main={isOpen && !(phone && chosen) ? <ActMenu main label="Add" icon={Plus} about="Add" acts={adds} on={node} /> : undefined}
      tools={isOpen && state.asks ? <Act quiet do={{ label: 'Lock it now', icon: Lock, does: () => session.lockNow() }} /> : undefined}
      strip={isOpen && state.sealed ? <Asks session={session} sealed={state.sealed} can={can} /> : undefined}
      panel={{ name: 'Comments', icon: MessageSquare, narrow: 'menu', children: <><NodeComments node={node} /><Lately node={node} most={4} /><WhoHas node={node} /></> }}
    >
      {covered ? <Nothing icon={Lock} title={node.name} />
        : state.at === 'opening' ? <Loading />
        : state.at === 'locked' ? <Nothing icon={Lock} title={`${node.name} is locked`} act={{ label: 'Open it', icon: LockOpen, does: () => void session.open(true) }} {...(state.older && { others: [{ label: 'It was brought back from a backup', does: () => void session.believe() }] })}>{state.why ?? 'It opens once you show that it is you, with a passkey or a code.'}</Nothing>
        : state.at === 'no-key' ? <NoKey session={session} hasFile={state.hasFile} name={node.name} />
        : state.at === 'waiting' ? <Waiting session={session} state={state} name={node.name} />
        : items.length === 0 ? <Nothing icon={KeyRound} title="Nothing in it yet" {...(can && { act: { label: state.asks ? 'Add a sign-in' : 'Add a variable', icon: Plus, does: () => askEntry(session, state.asks ? 'login' : 'variable', []) } })}>Add what you have to keep, or bring in what another password manager exported.</Nothing>
        : onlyVariables ? <Variables session={session} items={items} name={node.name} not={not} sections={sections} onRemove={remove} />
        : (
          <Split label="Entries" list={<Entries items={items} chosen={chosen} onOpen={choose} />} none={<Nothing icon={KeyRound} title="Pick an entry">Or add one.</Nothing>}>
            {one ? <EntryPage key={one.id} session={session} item={one} not={not} sections={sections} onRemove={remove} />
              : group.length > 0 ? <Variables session={session} items={group} name={node.name} not={not} sections={sections} onRemove={remove} section={group[0]?.seen.section ?? ''} />
              : null}
          </Split>
        )}
    </NodeScreen>
  );
}

/** A row of the list: an entry, or the variables of one section together. */
interface Row {
  id: string;
  name: string;
  note: string;
  sort: Sort;
  section: string;
}

function Entries({ items, chosen, onOpen }: { items: readonly Item[]; chosen: string | null; onOpen: (id: string) => void }) {
  const [words, setWords] = useState('');
  const seek = words.trim();
  const rows = useMemo((): Row[] => {
    const found = seek ? items.filter((one) => fits(one.seen, seek)) : items;
    const variables = new Map<string, number>();
    for (const one of found) if (one.seen.sort === 'variable') variables.set(sectionOf(one.seen), (variables.get(sectionOf(one.seen)) ?? 0) + 1);
    const first = (section: string) => items.find((one) => one.seen.sort === 'variable' && sectionOf(one.seen) === section)?.id ?? section;
    return [
      ...found.filter((one) => one.seen.sort !== 'variable').map((one): Row => ({ id: one.id, name: one.seen.title, note: about(one.seen), sort: one.seen.sort, section: sectionOf(one.seen) })),
      ...[...variables].map(([section, many]): Row => ({ id: first(section), name: section, note: count(many, 'variable'), sort: 'variable', section: NAMES.variable.many })),
    ];
  }, [items, seek]);
  const draw = useCallback((row: Row): Thing => ({ id: row.id, name: row.name, note: row.note, icon: ICONS[row.sort] }), []);
  return (
    <>
      <Find label="Find an entry" value={words} onFind={setWords}>{seek ? `${rows.length} found` : ''}</Find>
      {rows.length === 0 ? <Nothing title="Nothing fits" /> : <Browse label="Entries" lines={2} things={rows} draw={draw} group={(row) => row.section} chosen={chosen} onOpen={(row) => onOpen(row.id)} />}
    </>
  );
}

interface Line extends Cover {
  it: Item;
}

/** Variables, the same as on the page of a `.env` file. */
function Variables({ session, items, name, not, sections, onRemove, section }: {
  session: Session;
  items: readonly Item[];
  name: string;
  not: string | undefined;
  sections: readonly string[];
  onRemove: (items: readonly Item[]) => void;
  /** The one these are in, for a new one. Left out where the page adds them. */
  section?: string;
}) {
  const [words, setWords] = useState('');
  const [chosen, setChosen] = useState<ReadonlySet<string>>(new Set());
  const seek = words.trim();
  const shown = seek ? items.filter((one) => fits(one.seen, seek)) : items;
  const picked = shown.filter((one) => chosen.has(one.id));
  const some = picked.length > 0 ? picked : shown;
  const several = new Set(shown.map((one) => one.seen.section ?? '')).size > 1;
  const change = (item: Item) => { session.whole(item.id).then((entry) => { if (entry) askEntry(session, 'variable', sections, { item, entry }); }, (e: unknown) => say(whyNot(e))); };
  const acts: Acts<Line> = [
    { id: 'variable.change', label: 'Change', icon: Pencil, not: () => not, does: ({ it }) => change(it) },
    { id: 'variable.name', label: 'Copy the name', icon: Type, does: ({ it }) => { void navigator.clipboard?.writeText(it.seen.title).then(() => say(`${it.seen.title} copied`), () => say('This browser does not let us copy it.')); } }, '-',
    { id: 'variable.remove', label: 'Remove', icon: Trash2, not: () => not, does: ({ it }) => onRemove([it]) },
  ];
  return (
    <>
      {items.length > MANY && <Find label="Find a variable" value={words} onFind={setWords}>{seek ? `${shown.length} found` : ''}</Find>}
      <ActRow>
        {section !== undefined && <Act do={{ label: 'Add a variable', icon: Plus, not: () => not, does: () => askEntry(session, 'variable', sections, undefined, section) }} />}
        <Act do={{ label: picked.length > 0 ? `Copy ${picked.length}` : 'Copy all', icon: Copy, does: () => { copyVariables(session, some.map((one) => one.id)).catch((e: unknown) => say(whyNot(e))); } }} />
        <Act do={{ label: picked.length > 0 ? `Export ${picked.length}` : 'Export', icon: Download, does: () => askExport(session, name, some.map((one) => ({ id: one.id, sort: 'variable' })), false) }} />
        {picked.length > 0 && <Act do={{ label: `Remove ${picked.length}`, icon: Trash2, not: () => not, does: () => { setChosen(new Set()); onRemove(picked); } }} />}
      </ActRow>
      {shown.length === 0 ? <Nothing title="Nothing fits" /> : (
        <Covered
          label="Variables" names acts={acts} chosen={chosen} onChoose={setChosen}
          rows={shown.map((it): Line => ({ id: it.id, name: it.seen.title, it, note: several ? it.seen.section : undefined, ...(it.seen.has.includes('value') ? { get: (why) => session.reveal(it.id, 'value', why) } : { value: '' }) }))}
        />
      )}
    </>
  );
}

function askRules(session: Session, state: Open): void {
  const known = Object.keys(WITHIN);
  const now = String(state.within);
  const fields: Field[] = [
    ...(state.asks ? [] : [{ id: 'ask', name: 'Ask who somebody is', holds: 'bool', help: 'From then on it always asks. That cannot be taken back.' } satisfies Field]),
    { id: 'within', name: 'Asks again after', holds: { one_of: known.includes(now) ? known : [...known, now] }, required: true, options: { ...WITHIN, ...(!known.includes(now) && { [now]: { name: within(state.within) } }) }, when: (values) => state.asks || values.ask === true },
  ];
  show((close) => (
    <Dialog title="How it asks" onClose={close}>
      <Form fields={fields} start={{ within: now }} does="Save" onCancel={close} onSave={async (values) => {
        if (!state.asks && values.ask !== true) { close(); return undefined; }
        try {
          if (!(await session.rules({ within: Number(values.within), ...(!state.asks && { ask: true as const }) }))) return undefined;
        } catch (e) { return { '': whyNot(e) }; }
        close();
        say(`It asks again after ${within(Number(values.within))}`);
        return undefined;
      }}>
        <Text quiet small>The time counts from the moment somebody shows who they are. Everybody who can open the vault has the same.</Text>
      </Form>
    </Dialog>
  ));
}
