// The files that a computer gives, like any other folder. What is in them is never
// kept here: every folder is asked for on the computer.

import { askWhereToCopy, download, FileOn, go, type KindScreen, NodeScreen, pickFolder, useAddress, useKinds, useMe } from '@node-black/app';
import { type Answer, type Copying, type Entry, partOf, Problem, refInto, useClient } from '@node-black/client';
import { type Action, ActMenu, type Acts, acts as declare, Ago, Browse, type Column, count, Dialog, DropArea, Form, type Live, Loading, Nothing, rename, say, show, size, type Sort, Status, Strip, type Thing, useWords } from '@node-black/ui';
import { ArrowRight, Copy, Download, File, FolderInput, FolderPlus, Pencil, Plus, Square, Trash2, Upload } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import { Sides } from './computer.tsx';
import { type Going, goingIn, send, stop, watchGoing } from './sending.ts';

/** How often a folder is looked at again while somebody has it open. */
const AGAIN = 10_000;
const PAGE = 500;
/** Up to this size, a picture is shown in the list. */
const SMALL = 600_000;

interface Folder {
  items: readonly Entry[];
  loading: boolean;
  why: Error | undefined;
  /** Whether there is more than what is here. */
  more: boolean;
  again: () => void;
  bringMore: () => void;
}

/** What is in a folder on a computer. Nobody tells us when something changes there,
 * so it is asked for again. */
function useFolder(ref: string): Folder {
  const { wire } = useClient();
  const [state, setState] = useState<{ of: string; items: readonly Entry[]; next: string | null; why: Error | undefined }>({ of: '', items: [], next: null, why: undefined });
  const pages = useRef(1);
  const turn = useRef(0);
  const look = useCallback(async () => {
    const mine = ++turn.current;
    const items: Entry[] = [];
    let after: string | null = null;
    try {
      for (let page = 0; page < pages.current; page += 1) {
        const got: Answer<'list'> = await wire.run('list', { ref, limit: PAGE, ...(after !== null && { after }) });
        items.push(...got.items);
        after = got.next;
        if (after === null) break;
      }
      if (mine === turn.current) setState({ of: ref, items, next: after, why: undefined });
    } catch (e) {
      // What was here stays in sight while the computer is away.
      if (mine === turn.current) setState((was) => ({ of: ref, items: was.of === ref ? was.items : [], next: null, why: e instanceof Error ? e : new Error('It cannot be read') }));
    }
  }, [wire, ref]);
  useEffect(() => {
    pages.current = 1;
    void look();
    const timer = setInterval(() => { if (!document.hidden) void look(); }, AGAIN);
    const wake = () => { if (!document.hidden) void look(); };
    document.addEventListener('visibilitychange', wake);
    return () => { turn.current += 1; clearInterval(timer); document.removeEventListener('visibilitychange', wake); };
  }, [look]);
  return {
    items: state.of === ref ? state.items : [], loading: state.of !== ref, why: state.of === ref ? state.why : undefined, more: state.next !== null,
    again: () => void look(), bringMore: () => { pages.current += 1; void look(); },
  };
}

export function FileSide({ node, at }: KindScreen) {
  const client = useClient();
  const path = at.kind === 'path' ? at.path : '';
  const ref = path === '' ? node.ref : refInto(node.ref, path);
  const [what, setWhat] = useState<{ of: string; one?: Entry; why?: Error }>({ of: '' });
  useEffect(() => {
    if (path === '') return;
    let here = true;
    client.wire.run('get', { ref }).then((one) => here && setWhat({ of: ref, one }), (why: Error) => here && setWhat({ of: ref, why }));
    return () => { here = false; };
  }, [client, ref, path]);
  if (path === '') return <FolderPage node={node} at={at} folder={undefined} />;
  if (what.of !== ref) return <NodeScreen node={node} at={at} panel={null}><Loading /></NodeScreen>;
  if (!what.one) return <NodeScreen node={node} at={at} panel={null}><Why why={what.why} name={path.split('/').at(-1) ?? path} /></NodeScreen>;
  return what.one.holds_nodes ? <FolderPage node={node} at={at} folder={what.one} /> : <FileOn node={node} at={at} />;
}

/** Why there is nothing to see. */
function Why({ why, name }: { why: Error | undefined; name: string }) {
  const wrong = why instanceof Problem ? why.wrong : undefined;
  if (wrong?.error === 'unavailable') return <Nothing title="This computer is not connected">Its files are there again once it is.</Nothing>;
  if (wrong?.error === 'not_found') return <Nothing title={`${name} is not there any more`}>Somebody moved or removed it.</Nothing>;
  return <Nothing title={why?.message ?? 'It cannot be read'} />;
}

const mayChange = (one: Entry | undefined): string | undefined => (one?.facts.only_look === true ? 'This computer gives it only to look at' : undefined);

function FolderPage({ node, at, folder }: { node: Entry; at: KindScreen['at']; folder: Entry | undefined }) {
  const client = useClient();
  const me = useMe();
  const address = useAddress();
  const { ago } = useWords();
  const { leadOf } = useKinds();
  const writes = node.level === 'write' || node.level === 'admin';
  const ref = folder?.ref ?? node.ref;
  const { items, loading, why, more, again, bringMore } = useFolder(ref);
  const going = useSyncExternalStore(watchGoing, () => goingIn(ref));
  const [sort, setSort] = useState<Sort>({ by: 'name', down: false });
  // What was sent is there now.
  const left = going.length;
  useEffect(() => { again(); }, [left]);

  const fail = (e: unknown) => { say(e instanceof Error ? e.message : 'That did not work'); again(); };
  const open = (one: Entry) => { if (one.kind !== 'other') go(address(node, { at: partOf(one.ref) })); };
  const all = useMemo(() => declare<Entry>()('there', {
    open: { label: 'Open', icon: ArrowRight, keys: 'Enter', fits: (on) => on.kind !== 'other', does: open },
    download: { label: 'Download', icon: Download, fits: (on) => on.bytes !== null, does: (on) => download(client.wire.address({ ref: on.ref }, { download: true }), on.name) },
    copy: { label: 'Copy to', icon: Copy, fits: (on) => on.kind !== 'other', does: (on) => askWhereToCopy({ client, nodes: [on], lead: leadOf(on), leadOf, top: me?.top.ref }) },
    rename: {
      label: 'Rename', icon: Pencil, keys: 'F2', not: mayChange,
      does: (on) => rename(on.ref, (name) => { client.wire.run('move', { ref: on.ref, name }).then(again, fail); }),
    },
    move: {
      label: 'Move', icon: FolderInput, not: mayChange,
      does: (on) => pickFolder({ client, node: on, lead: leadOf(on), leadOf, top: node.ref, onPick: (to) => { client.wire.run('move', { ref: on.ref, to: to.ref }).then(() => { say(`${on.name} is now in ${to.name}`); again(); }, fail); } }),
    },
    trash: {
      label: 'Move to trash', icon: Trash2, keys: 'Backspace', not: mayChange,
      does: (on) => { client.wire.run('trash', { ref: on.ref }).then(() => { say(`${on.name} is in the trash of ${node.name}`); again(); }, fail); },
    },
  }), [client, node, me?.top.ref, leadOf, ref]);
  // The folders that the computer gives stay where they are.
  const mine: Acts<Entry> = folder ? [all.open, '-', all.download, all.copy, '-', all.rename, all.move, '-', all.trash] : [all.open, all.copy];

  const pick = () => {
    const input = document.createElement('input');
    input.type = 'file';
    input.multiple = true;
    input.onchange = () => send(client.wire, ref, [...(input.files ?? [])]);
    input.click();
  };
  const adding: Acts<Entry> = [
    { id: 'there.files', label: 'Files from this device', icon: Upload, not: mayChange, does: pick },
    { id: 'there.folder', label: 'Folder', icon: FolderPlus, not: mayChange, does: () => askName(node, (name) => client.wire.run('create', { in: ref, name, kind: 'folder' }).then(again)) },
  ];

  const sorted = useMemo(() => {
    const by = (one: Entry) => (sort.by === 'bytes' ? one.bytes : one.changed) ?? -1;
    const named = (a: Entry, b: Entry) => Number(b.holds_nodes) - Number(a.holds_nodes) || a.name.localeCompare(b.name, undefined, { numeric: true });
    const out = items.toSorted(sort.by === 'name' ? named : (a, b) => by(a) - by(b) || named(a, b));
    return sort.down ? out.reverse() : out;
  }, [items, sort]);
  const draw = useCallback((one: Entry): Thing => ({
    // A picture comes whole from the computer. A large one is not worth it here.
    ...((one.bytes ?? 0) > SMALL ? { icon: File } : leadOf(one)), id: one.ref, name: one.name, holds: one.holds_nodes, dim: one.kind === 'other',
    note: one.kind === 'other' ? 'Cannot be opened' : [one.changed !== null && ago(one.changed), one.bytes !== null && size(one.bytes)].filter(Boolean).join(' · ') || undefined,
  }), [leadOf, ago]);
  const change = folder && writes && !mayChange(folder);
  const page = (
    <NodeScreen
      node={node} at={at} panel={null} people={false}
      {...(folder ? { acts: mine.map((one) => (one === '-' ? one : onFolder(one, folder))) } : { back: { to: address(node), name: node.name } })}
      {...(folder && writes && { main: <ActMenu main label="Add" icon={Plus} about="Add" acts={adding} on={folder} /> })}
      strip={why && !loading && items.length > 0 ? <Strip tone="attention" title="This is how it looked a moment ago.">{why.message}</Strip> : undefined}
    >
      {!folder && <Sides node={node} at="files" />}
      <Copies />
      {going.length > 0 && <Sending all={going} />}
      {loading ? <Loading /> : why && items.length === 0 ? <Why why={why} name={folder?.name ?? node.name} />
        : items.length === 0 ? (
          folder ? <Nothing title={`Nothing in ${folder.name}`} {...(change && { act: { label: 'Files from this device', icon: Plus, does: pick } })} />
            : <Nothing title="This computer gives no folders">Which ones is set on the computer itself, below [files] in its settings.</Nothing>
        ) : (
          <Browse
            label={folder ? `In ${folder.name}` : 'Folders'} things={sorted} draw={draw} columns={COLUMNS} acts={mine} onOpen={open}
            {...(folder && change && { many: [{ id: 'there.trash-all', label: 'Move to trash', icon: Trash2, keys: 'Backspace', does: (some: readonly Entry[]) => { Promise.all(some.map((one) => client.wire.run('trash', { ref: one.ref }))).then(() => { say(`${count(some.length, 'thing')} in the trash of ${node.name}`); again(); }, fail); } }, { id: 'there.copy-all', label: 'Copy to', icon: Copy, does: (some: readonly Entry[]) => askWhereToCopy({ client, nodes: some, leadOf, top: me?.top.ref }) }] })}
            {...(!more && { sort })} onSort={setSort} {...(more && { onEnd: bringMore })} swipe={{ left: 'there.trash', right: 'there.download' }}
          />
        )}
    </NodeScreen>
  );
  if (!change) return page;
  return (
    <DropArea onFiles={(files, into) => send(client.wire, items.find((one) => one.ref === into)?.holds_nodes ? (into ?? ref) : ref, files)} may={(into) => items.find((one) => one.ref === into)?.holds_nodes === true} says={() => `Drop to add to ${folder.name}`}>
      {page}
    </DropArea>
  );
}

/** An action for something in a list, on the page of it. */
const onFolder = (one: Action<Entry>, folder: Entry): Action<Entry> => ({
  ...one, id: `${one.id}.this`, keys: undefined, fits: () => !['there.open', 'there.rename', 'there.trash', 'there.move'].includes(one.id) && (one.fits?.(folder) ?? true), not: () => one.not?.(folder), does: () => one.does(folder),
} as Action<Entry>);

const COLUMNS: readonly Column<Entry>[] = [
  { id: 'changed', name: 'Changed', sorts: true, matters: 1, of: (one) => one.changed !== null && <Ago at={one.changed} /> },
  { id: 'bytes', name: 'Size', size: 'number', sorts: true, matters: 2, of: (one) => (one.bytes === null ? '' : size(one.bytes)) },
];

function askName(node: Entry, make: (name: string) => Promise<unknown>): void {
  show((close) => (
    <Dialog title={`New folder on ${node.name}`} onClose={close}>
      <Form
        does="Make it" onCancel={close} start={{ name: '' }} fields={[{ id: 'name', name: 'Name', holds: 'text', required: true }]}
        onSave={async ({ name }) => {
          try {
            await make(typeof name === 'string' ? name : '');
            close();
            return undefined;
          } catch (e) {
            return { name: e instanceof Error ? e.message : 'That did not work' };
          }
        }}
      />
    </Dialog>
  ));
}

/** What is on its way to this folder. */
function Sending({ all }: { all: readonly Going[] }) {
  const liveOf = (one: Going): Live => (one.why ? { tone: 'trouble', text: one.why } : { tone: 'moving', text: `${Math.floor(one.done * 100)}%` });
  return (
    <Browse
      label="On its way" things={all} draw={(one) => ({ id: one.id, name: one.name, icon: Upload, live: liveOf(one) })} onOpen={() => {}}
      columns={[{ id: 'now', name: 'On its way', size: 'long', matters: 9, of: (one: Going) => <Status live={liveOf(one)} /> }]}
      acts={[{ id: 'going.stop', label: 'Stop', icon: Square, does: (one: Going) => stop(one.id) }]}
    />
  );
}

/** What is being copied right now, from here or to here. */
function Copies() {
  const { wire } = useClient();
  const [all, setAll] = useState<readonly Copying[]>([]);
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout>;
    let here = true;
    const look = async () => {
      const now = await wire.run('copies', {}).catch(() => []);
      if (!here) return;
      const busy = now.filter((one) => one.busy);
      setAll(busy);
      timer = setTimeout(look, busy.length > 0 ? 1_000 : 4_000);
    };
    void look();
    return () => { here = false; clearTimeout(timer); };
  }, [wire]);
  return all.map((one) => (
    <Strip key={one.id} title={`Copying ${one.names.length === 1 ? one.names[0] : count(one.names.length, 'thing')} to ${one.to_name}.`} act={{ label: 'Stop', does: () => { void wire.run('stop_copy', { id: one.id }); } }}>
      {[count(one.files, 'file'), size(one.bytes)].join(', ')}
    </Strip>
  ));
}
