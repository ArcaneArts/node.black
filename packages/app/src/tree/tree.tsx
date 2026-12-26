// A folder: everything in it, and a look at whatever is chosen.

import { type Entry, newId, useAskAll, useClient, useGoing, useInside } from '@node-black/client';
import { Act, ActMenu, acts, Browse, type Column, DropArea, Loading, type Live, NotHere, Nothing, rename, say, size, type Sort, Status, type Thing, useWidth, useWords } from '@node-black/ui';
import { FilePlus2, FolderPlus, LayoutGrid, Plus, Rows3, Trash2, Upload } from 'lucide-react';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { NodeScreen } from '../node-screen.tsx';
import { useNodeActs } from '../node-acts.tsx';
import { useCustomizeMany } from '../customize.tsx';
import { go, useRoute, withQuery } from '../route.ts';
import { isMade, useAddress, useDevice, useKinds, useMe, useSetup } from '../setup.tsx';
import { quickNode } from '../quick/node-quick.tsx';
import { NodeLook } from './look.tsx';
import { useNow } from './now.ts';
import { arriving, bytesOf, changeOf, opens, sorted, unmade } from './rows.ts';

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
  const customizeMany = useCustomizeMany();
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

  /** Has a row, and a name is being typed for it. It is made after that. */
  const [fresh, setFresh] = useState<Entry | null>(null);
  const going = useMemo(() => arriving(moving, node, me?.user), [moving, node, me]);
  const things = useMemo(() => [...(fresh ? [fresh] : []), ...(more ? items : sorted(items, sort)), ...going.map((one) => one.node)], [items, more, sort, going, fresh]);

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
      note: one.level === null ? undefined : [changeOf(one, ago), bytes ? size(bytes) : ''].filter(Boolean).join(' · '),
      dim: shut(one) || (!online && sync === 'online'),
    };
  }, [leadOf, coverOf, liveOf, shut, device, round, online, ago]);
  // Most of the time nothing is going on, and an empty column only takes the room.
  const happens = shown.some((one) => liveOf(one) !== undefined);
  const columns = useMemo((): Column<Entry>[] => [
    ...(happens ? [{ id: 'now', name: 'Right now', size: 'long', matters: 9, of: (one) => { const live = liveOf(one); return live && <Status live={live} />; } } satisfies Column<Entry>] : []),
    { id: 'at', name: 'Changed', sorts: true, matters: 5, of: (one) => changeOf(one, ago) },
    { id: 'bytes', name: 'Size', size: 'number', sorts: true, matters: 3, of: (one) => { const bytes = bytesOf(one); return one.level === null || bytes === null ? '' : size(bytes); } },
  ], [liveOf, ago, happens]);

  const covers = items.filter((one) => coverOf(one) !== undefined).length;
  const wish = query.get('as');
  const pictures = wish ? wish === 'pictures' : items.length > 0 && covers > items.length * 0.8;
  const one = chosen ? shown.find((each) => each.ref === chosen && isMade(each)) : undefined;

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
  /** Lets them name something at once, and then makes it. Waiting for the server
   * first would lose what somebody types right away. */
  const make = (kind: string, name: string, text?: string) => {
    if (pictures) go(withQuery(query, { as: 'rows' }));
    const one = unmade(newId(), { name, kind }, node, me?.user);
    setFresh(one);
    set({ chosen: one.ref });
    rename(one.ref, (to) => {
      setFresh(null);
      client.do('create', { in: node.ref, name: to, kind, rename: true, ...(text !== undefined && { text }) }, { onDone: ({ entry }) => set({ chosen: entry.ref }) });
    }, {
      isNew: true,
      why: (to) => (items.some((each) => each.name.toLowerCase() === to.toLowerCase()) ? `There is something called ${to} here already` : undefined),
      onLeave: () => { setFresh(null); set({ chosen: null }); },
    });
  };
  const adding = useMemo(() => {
    const all = acts<Entry>()('add', {
      files: { label: `Files from ${device.name}`, icon: Upload, does: pick },
      folder: { label: 'Folder', icon: FolderPlus, does: () => make('folder', 'new folder') },
      document: { label: 'Document', icon: FilePlus2, does: () => make('file', 'untitled.md', '') },
    });
    const isUsers = node.ref === me?.users;
    const more = drivers.flatMap((each) => Object.entries(each.kinds)).flatMap(([kind, { adds, icon }]) => (adds && isUsers === ('in' in adds && adds.in === 'users') ? [{ id: `add.${kind}`, label: adds.label, icon: adds.icon ?? icon, does: () => ('does' in adds ? adds.does(node) : make(kind, adds.name)) }] : []));
    // Only avatars have a folder in there, and anybody makes one.
    if (isUsers) return more;
    // A note is the same page of text, and two names for one thing help nobody.
    const writes = drivers.some((each) => Object.values(each.kinds).some(({ adds }) => adds !== undefined && 'name' in adds && adds.name.endsWith('.md')));
    return [all.files, all.folder, ...(writes ? [] : [all.document]), ...(more.length > 0 ? ['-' as const, ...more] : [])];
  }, [device.name, drivers, node, me?.users, pictures, query]);

  const canWrite = node.ref === me?.users || node.level === 'write' || node.level === 'admin';
  const missing = !online && items.length === 0 && error !== undefined;
  const toggle = { label: pictures ? 'Show as a list' : 'Show as pictures', icon: pictures ? Rows3 : LayoutGrid, does: () => go(withQuery(query, { as: pictures ? 'rows' : 'pictures' })) };

  return (
    <DropArea
      {...(canWrite && node.ref !== me?.users && { onFiles: (list: File[], into: string | null) => send(list, into ?? node.ref) })}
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
            label="Contents" things={things} draw={draw} columns={columns} as={pictures ? 'pictures' : 'rows'} looks quick={quickNode}
            acts={nodeActs} many={[customizeMany, '-', { id: 'nodes.trash', label: 'Move to trash', icon: Trash2, keys: 'Backspace', does: (all) => { const its = all.map((each) => client.do('trash', { ref: each.ref })); say(`${all.length} things are in the trash`, () => { for (const it of its) it.undo(); }); } }]}
            chosen={chosen} onChoose={(each) => set({ chosen: each.ref })} onOpen={(each) => { if (isMade(each)) go(address(each)); }}
            inside={inside} open={open} onOpenInside={(each, to) => { const next = new Set(open); if (to) next.add(each.ref); else next.delete(each.ref); set({ open: next }); }}
            {...(!more && { sort })} onSort={(to) => set({ sort: to })} onEnd={bringMore} swipe={{ left: 'node.trash', right: 'node.share' }}
          />
        )}
      </NodeScreen>
    </DropArea>
  );
}
