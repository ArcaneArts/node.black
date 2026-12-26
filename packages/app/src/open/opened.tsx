// What somebody sees who has a link and no account: one file, or one folder and
// what is in it. There is nothing to change here, and nobody's name.

import { Client, ClientProvider, type Entry, memoryKeep, Problem, Unreachable, useClient, useGoing, useInside, useNode, type Wire } from '@node-black/client';
import { writing } from '@node-black/editor/small';
import { Act, type Acts, acts, Browse, type Column, type Host, Loading, Nothing, Offline, type PathPart, PLAIN, Screen, size, type Thing, Ui, useWidth, useWords } from '@node-black/ui';
import { Download, File, Folder } from 'lucide-react';
import { lazy, type ReactNode, Suspense, useCallback, useMemo } from 'react';
import type { DriverWeb } from '../driver.ts';
import { go } from '../route.ts';
import { load } from '../setup.tsx';
import { download } from '../node-acts.tsx';
import { sorted } from '../tree/rows.ts';
import { type Open, pathIn, toOpen } from './address.ts';
import { OpenContext, useOpen } from './context.ts';

/** With the editor, which is large. */
const Text = lazy(() => import('./text.tsx'));
/** A text on the page of a link. For the `opened` of a driver. */
export const OpenedText = (props: { node: Entry; what: 'page' | 'rich' | 'code' | 'plain'; not: (why: string) => ReactNode }) => <Suspense fallback={<Loading as="page" />}><Text {...props} /></Suspense>;

export function Opened({ open: { link, path }, wire, drivers }: { open: Open; wire: Wire; drivers: readonly DriverWeb[] }) {
  // Nothing stays on this device. The link may end, and it may not be theirs.
  const client = useMemo(() => new Client({ wire, me: '', keep: memoryKeep() }), [wire]);
  const opening = useMemo(() => ({ link, drivers }), [link, drivers]);
  return (
    <ClientProvider client={client}>
      {/* The plain colors, whoever uses this device otherwise. */}
      <OpenContext value={opening}><Ui host={STRANGER} colors={PLAIN}><Page path={path} /></Ui></OpenContext>
    </ClientProvider>
  );
}

/** Nobody is signed in, and nobody is named. */
const STRANGER: Host = {
  go, href: (to) => to, me: '', now: Date.now, device: 'this device', person: (id) => ({ id, name: 'Somebody', is: 'person' }),
  ...writing({ find: async () => [], ours: () => null, open: (to) => { if ('address' in to && /^https?:/i.test(to.address)) window.open(to.address, '_blank', 'noopener,noreferrer'); }, picture: () => null }),
};

function Page({ path }: { path: string }) {
  const { link, drivers } = useOpen();
  const { data: node, error } = useNode(path);
  const { online, since } = useGoing();
  const strip = !online && node && <Offline since={since} />;
  const name = path.split('/').at(-1) ?? '';
  if (!node) {
    if (error instanceof Unreachable) return <Bare><Nothing title="The server cannot be reached right now">Try again in a moment.</Nothing></Bare>;
    if (!error) return <Bare><Loading /></Bare>;
    // At the top it is the link itself. Whether it ended, was taken back or never
    // was one is the same for whoever has it.
    if (path === '/' || (error instanceof Problem && error.wrong.error === 'not_found' && error.wrong.what === 'this link')) return <Bare><Nothing title="This link does not work any more">It ended, or somebody took it back. Ask whoever sent it to you for another one.</Nothing></Bare>;
    return <Bare><Nothing title={`${name} is not here`} act={{ label: 'Go to the start', does: () => go(toOpen(link)) }}>It was moved or removed.</Nothing></Bare>;
  }
  const parts: PathPart[] = [...node.above.map((one, i) => ({ id: one.ref, name: one.name, to: toOpen(link, pathIn({ ...one, above: node.above.slice(0, i) })) })), { id: node.ref, name: node.name, to: toOpen(link, pathIn(node)) }];
  const up = parts.at(-2);
  const around = { path: parts, ...(up && { back: { to: up.to, name: up.name } }), strip };
  if (node.holds_nodes) return <Inside key={node.ref} node={node} around={around} />;
  const own = drivers.map((one) => one.kinds[node.kind]?.opened).find((one) => one !== undefined);
  if (!own) return <Screen {...around}><Nothing title={`${node.name} cannot be shown through a link`}>Only somebody with an avatar here sees what is in it.</Nothing></Screen>;
  const Own = load(own.screen);
  return (
    <Screen {...around} room={own.room?.(node) ?? 'normal'} {...(own.saves !== false && { main: <Save node={node} /> })}>
      <Suspense fallback={<Loading />}><Own key={node.ref} node={node} /></Suspense>
    </Screen>
  );
}

const Bare = ({ children }: { children: ReactNode }) => <Screen title="">{children}</Screen>;

const Save = ({ node }: { node: Entry }) => {
  const client = useClient();
  return <Act main do={{ label: 'Download', icon: Download, does: () => save(client, node) }} />;
};
const save = (client: Client, node: Entry) => download(client.wire.address({ ref: node.ref }, { download: true }), node.name);

function Inside({ node, around }: { node: Entry; around: { path: PathPart[]; back?: { to: string; name: string }; strip: ReactNode } }) {
  const { link, drivers } = useOpen();
  const client = useClient();
  const { ago } = useWords();
  const phone = useWidth() === 'phone';
  const { items, more, bringMore, loading } = useInside(node.ref);
  // Only all of it can be put in order. Until then it is as the server sorts it.
  const things = useMemo(() => (more ? items : sorted(items, BY_NAME)), [items, more]);
  const draw = useCallback((one: Entry): Thing => {
    const kind = drivers.map((each) => each.kinds[one.kind]).find((each) => each !== undefined);
    return { id: one.ref, name: one.name, icon: kind?.iconOf?.(one) ?? kind?.icon ?? (one.holds_nodes ? Folder : File), note: phone ? about(one, ago) : undefined };
  }, [drivers, ago, phone]);
  const columns = useMemo((): Column<Entry>[] => [
    { id: 'at', name: 'Changed', matters: 5, of: (one) => (one.changed ? ago(one.changed) : '') },
    { id: 'bytes', name: 'Size', size: 'number', matters: 3, of: (one) => (one.bytes ? size(one.bytes) : '') },
  ], [ago]);
  const all = useMemo((): Acts<Entry> => Object.values(acts<Entry>()('open', {
    save: { label: 'Download', icon: Download, fits: (one) => one.bytes !== null && !one.holds_nodes, does: (one) => save(client, one) },
  })), [client]);
  return (
    <Screen {...around}>
      {things.length > 0 ? <Browse label={node.name} things={things} draw={draw} columns={columns} acts={all} onOpen={(one) => go(toOpen(link, pathIn(one)))} onEnd={() => { if (more) bringMore(); }} />
        : loading || more ? <Loading /> : <Nothing title="Nothing is in here yet" />}
    </Screen>
  );
}
const BY_NAME = { by: 'name', down: false } as const;
const about = (one: Entry, ago: (at: number) => string) => [one.changed && ago(one.changed), one.bytes && size(one.bytes)].filter(Boolean).join(' · ');
