// A folder: everything in it, and a look at whatever is chosen.

import { type Entry, useAskAll, useClient, useGoing, useInside } from '@node-black/client';
import { Act, ActMenu, acts, Browse, type Column, DropArea, Loading, type Live, NotHere, Nothing, rename, say, size, type Sort, Status, type Thing, useWidth, useWords } from '@node-black/ui';
import { FilePlus2, FolderPlus, LayoutGrid, Plus, Rows3, Upload } from 'lucide-react';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { NodeScreen } from '../node-screen.tsx';
import { useNodeActs } from '../node-acts.tsx';
import { go, useRoute, withQuery } from '../route.ts';
import { useAddress, useDevice, useKinds, useMe, useSetup } from '../setup.tsx';
import { NodeLook } from './look.tsx';
import { arriving, bytesOf, opens, sorted } from './rows.ts';

/** What someone left behind in a folder, for when they come back. */
interface Left {
  chosen: string | null;
  open: ReadonlySet<string>;
  sort: Sort;
}
const left = new Map<string, Left>();
const FRESH: Left = { chosen: null, open: new Set(), sort: { by: 'name', down: false } };
/** Makes a folder open at one of its things. */
export const chooseIn = (folder: string, ref: string): void => void left.set(folder, { ...(left.get(folder) ?? FRESH), chosen: ref });

/** What each row says is going on: what its driver reports, or who is there. */
function useNow(nodes: readonly Entry[]): ReadonlyMap<string, Live> {
  const { nowOf } = useKinds();
  const { online } = useGoing();
  const me = useMe();
  // A folder with thousands of files would be thousands of questions.
  const few = nodes.length <= 300 ? nodes : [];
  const asks = few.filter((one) => one.level !== null && one.kind !== 'folder');
  const statuses = useAskAll('get_status', asks.map((one) => ({ ref: one.ref })));
  const seen = useAskAll('here', online ? asks.filter((one) => one.kind === 'file' || one.kind === 'user').map((one) => ({ ref: one.ref })) : []);
  return useMemo(() => {
    const out = new Map<string, Live>();
    asks.forEach((one, i) => {
      const live = nowOf(one, statuses[i]?.data);
      if (live) out.set(one.ref, live);
      else if (one.ref === `node:${me?.user.id}`) out.set(one.ref, { tone: 'quiet', text: 'You' });
    });
    asks.filter((one) => one.kind === 'file' || one.kind === 'user').forEach((one, i) => {
      const [first, ...rest] = (seen[i]?.data ?? []).filter((who) => who.user.id !== me?.user.id);
      if (!first || out.has(one.ref)) return;
      const typing = (first.place as { typing?: unknown } | null)?.typing === true;
      out.set(one.ref, { tone: 'quiet', text: `${first.user.name}${rest.length > 0 ? ` and ${rest.length} more are` : ' is'} ${typing ? 'editing' : 'here'}` });
    });
    return out;
  }, [statuses, seen, nowOf, me]);
}

export function Tree({ node }: { node: Entry }) {
  const client = useClient();
  const { ago } = useWords();
  const { query } = useRoute();
  const address = useAddress();
  const device = useDevice();
  const { drivers } = useSetup();
  const { leadOf, coverOf, shut } = useKinds();
  const me = useMe();
  const { online, moving } = useGoing();
  const phone = useWidth() === 'phone';
  const nodeActs = useNodeActs();
  const { items, more, bringMore, loading, error } = useInside(node.level === null ? null : node.ref);

  const [{ chosen, open, sort }, setHere] = useState<Left>(() => left.get(node.ref) ?? FRESH);
  const set = useCallback((change: Partial<Left>) => setHere((now) => {
    const next = { ...now, ...change };
    left.set(node.ref, next);
    return next;
  }), [node.ref]);

  // Sorting by anything else than the name needs all of it.
  useEffect(() => {
    if (more && sort.by !== 'name') bringMore();
  }, [more, sort.by, items.length]);

  const going = useMemo(() => arriving(moving, node, me?.user.id ?? ''), [moving, node, me]);
  const things = useMemo(() => [...(more ? items : sorted(items, sort)), ...going.map((one) => one.node)], [items, more, sort, going]);

  // What is inside the folders that are open in place.
  const openRefs = useMemo(() => [...open], [open]);
  const insides = useAskAll('list', openRefs.map((ref) => ({ ref })));
  const inside = useCallback((one: Entry) => {
    const found = insides[openRefs.indexOf(one.ref)]?.data?.items;
    return found && sorted(found, sort);
  }, [insides, openRefs, sort]);

  const shown = useMemo(() => [...things, ...insides.flatMap((one) => one.data?.items ?? [])], [things, insides]);
  const now = useNow(shown);
  const liveOf = useCallback((one: Entry): Live | undefined => (shut(one) ? { tone: 'quiet', text: 'No access' } : (going.find((each) => each.node.ref === one.ref)?.live ?? now.get(one.ref))), [now, going, shut]);
  const round = device.round();
  const draw = useCallback((one: Entry): Thing => {
    const sync = one.level === null ? undefined : device.of(one.ref);
    const bytes = bytesOf(one);
    return {
      id: one.ref, name: one.name, ...leadOf(one), cover: coverOf(one), live: liveOf(one), sync, holds: opens(one) && one.level !== null,
      note: `${one.changed_by?.user?.name ?? ''}${one.changed ? `, ${ago(one.changed)}` : ''}${bytes ? ` · ${size(bytes)}` : one.holds_nodes ? ' · Empty' : ''}`,
      dim: shut(one) || (!online && sync === 'online'),
    };
  }, [leadOf, coverOf, liveOf, shut, device, round, online, ago]);
  const columns = useMemo((): Column<Entry>[] => [
    { id: 'now', name: 'Right now', size: 'long', matters: 9, of: (one) => { const live = liveOf(one); return live && <Status live={live} />; } },
    { id: 'at', name: 'Changed', sorts: true, matters: 5, of: (one) => (one.changed ? `${one.changed_by?.user?.name ?? 'Somebody'}, ${ago(one.changed)}` : '') },
    { id: 'bytes', name: 'Size', size: 'number', sorts: true, matters: 3, of: (one) => { const bytes = bytesOf(one); return one.level === null ? '' : bytes ? size(bytes) : one.holds_nodes ? 'Empty' : bytes === 0 ? size(0) : ''; } },
  ], [liveOf, ago]);

  const covers = items.filter((one) => coverOf(one) !== undefined).length;
  const wish = query.get('as');
  const pictures = wish ? wish === 'pictures' : items.length > 0 && covers > items.length * 0.8;
  const one = chosen ? shown.find((each) => each.ref === chosen) : undefined;

  const send = (list: readonly File[], into: string) => {
    for (const file of list) client.do('create', { in: into, name: file.name, rename: true }, { bytes: file, onDone: ({ entry }) => device.keep?.(entry.ref, 'here') });
    if (into !== node.ref) set({ open: new Set(open).add(into) });
  };
  const pick = () => {
    const input = document.createElement('input');
    input.type = 'file';
    input.multiple = true;
    input.onchange = () => send([...(input.files ?? [])], node.ref);
    input.click();
  };
  /** Makes something and lets them name it at once. */
  const make = (kind: string, name: string, text?: string) => {
    client.do('create', { in: node.ref, name, kind, rename: true, ...(text !== undefined && { text }) }, {
      onDone: ({ entry }) => {
        set({ chosen: entry.ref });
        if (pictures) go(withQuery(query, { as: 'rows' }));
        rename(entry.ref, (to) => client.do('move', { ref: entry.ref, name: to }));
      },
    });
  };
  const adding = useMemo(() => {
    const all = acts<Entry>()('add', {
      files: { label: `Files from ${device.name}`, icon: Upload, does: pick },
      folder: { label: 'Folder', icon: FolderPlus, does: () => make('folder', 'new folder') },
      document: { label: 'Document', icon: FilePlus2, does: () => make('file', 'untitled.md', '') },
    });
    const more = drivers.flatMap((each) => Object.entries(each.kinds)).flatMap(([kind, { adds, icon }]) => (adds ? [{ id: `add.${kind}`, label: adds.label, icon: adds.icon ?? icon, does: () => make(kind, adds.name) }] : []));
    return [all.files, all.folder, all.document, ...(more.length > 0 ? ['-' as const, ...more] : [])];
  }, [device.name, drivers, node.ref, pictures, query]);

  const canWrite = node.level === 'write' || node.level === 'admin';
  const missing = !online && items.length === 0 && error !== undefined;
  const toggle = { label: pictures ? 'Show as a list' : 'Show as pictures', icon: pictures ? Rows3 : LayoutGrid, does: () => go(withQuery(query, { as: pictures ? 'rows' : 'pictures' })) };

  return (
    <DropArea
      {...(canWrite && { onFiles: (list: File[], into: string | null) => send(list, into ?? node.ref) })}
      onMove={(ids, into) => {
        const moved = ids.flatMap((id) => shown.find((each) => each.ref === id) ?? []);
        const to = shown.find((each) => each.ref === into);
        const all = moved.map((each) => client.do('move', { ref: each.ref, to: into }));
        say(`${moved.length === 1 ? moved[0]?.name : `${moved.length} things`} moved to ${to?.name}`, () => { for (const it of all) it.undo(); });
      }}
      may={(into) => { const to = shown.find((each) => each.ref === into); return to?.holds_nodes === true && (to.level === 'write' || to.level === 'admin'); }}
      says={(into, dragged) => { const to = into ? shown.find((each) => each.ref === into)?.name : node.name; return dragged > 0 ? `Move to ${to}` : `Drop to add to ${to}`; }}
    >
      <NodeScreen
        node={node}
        // On a phone it is in the menu, where there is room for it.
        {...(items.length > 0 && !loading && (phone ? { acts: [{ ...toggle, id: 'tree.view' }] } : { tools: <Act quiet do={toggle} /> }))}
        {...(canWrite && { main: <ActMenu main label="Add" icon={Plus} about="Add" acts={adding} on={node} /> })}
        panel={loading || missing ? null : { name: 'Preview', narrow: 'gone', children: <NodeLook key={(one ?? node).ref} node={one ?? node} isPlace={!one} /> }}
      >
        {missing ? <NotHere name={node.name} /> : loading ? <Loading /> : things.length === 0 ? (
          <Nothing title={`Nothing in ${node.name} yet`} {...(canWrite && { act: { label: `Files from ${device.name}`, icon: Plus, does: pick } })}>{canWrite ? (phone ? 'Pick some to start.' : 'Drop files anywhere in this window, or pick some.') : 'What people add here shows up by itself.'}</Nothing>
        ) : (
          <Browse
            label="Contents" things={things} draw={draw} columns={columns} as={pictures ? 'pictures' : 'rows'} looks
            acts={nodeActs} many={[{ id: 'nodes.trash', label: 'Move to trash', keys: 'Backspace', does: (all) => { const its = all.map((each) => client.do('trash', { ref: each.ref })); say(`${all.length} things are in the trash`, () => { for (const it of its) it.undo(); }); } }]}
            chosen={chosen} onChoose={(each) => set({ chosen: each.ref })} onOpen={(each) => go(address(each), each.ref)}
            inside={inside} open={open} onOpenInside={(each, to) => { const next = new Set(open); if (to) next.add(each.ref); else next.delete(each.ref); set({ open: next }); }}
            {...(!more && { sort })} onSort={(to) => set({ sort: to })} onEnd={bringMore} swipe={{ left: 'node.trash', right: 'node.share' }}
          />
        )}
      </NodeScreen>
    </DropArea>
  );
}
