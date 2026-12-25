// What somebody sees who has a link and no account: one file, or one folder and
// what is in it. There is nothing to change here, and nobody's name.

import { Client, ClientProvider, type Entry, memoryKeep, Problem, Unreachable, useGoing, useInside, useNode, type Wire } from '@node-black/client';
import { writing } from '@node-black/editor/small';
import { Act, type Acts, acts, Browse, type Column, type Host, Loading, Nothing, Offline, type PathPart, Screen, size, type Theme, type Thing, Ui, useWidth, useWords } from '@node-black/ui';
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

export function Opened({ open: { link, path }, wire, drivers, theme = 'system' }: { open: Open; wire: Wire; drivers: readonly DriverWeb[]; theme?: Theme }) {
  // Nothing stays on this device. The link may end, and it may not be theirs.
  const client = useMemo(() => new Client({ wire, me: '', keep: memoryKeep() }), [wire]);
  const opening = useMemo(() => ({ link, drivers }), [link, drivers]);
  return (
    <ClientProvider client={client}>
      <OpenContext value={opening}><Ui host={STRANGER} theme={theme}><Page path={path} /></Ui></OpenContext>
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
  if (!own) return <Screen {...around}><Nothing title={`${node.name} cannot be shown through a link`}>Only people with an account see what is in it.</Nothing></Screen>;
  const Own = load(own.screen);
  return (
    <Screen {...around} room={own.room?.(node) ?? 'normal'} {...(own.saves !== false && { main: <Save node={node} /> })}>
      <Suspense fallback={<Loading />}><Own key={node.ref} node={node} /></Suspense>
    </Screen>
  );
}

const Bare = ({ children }: { children: ReactNode }) => <Screen title="">{children}</Screen>;

function useSave(): (node: Entry) => void {
  const { client } = useSaving();
  return useCallback((node) => download(client.address({ ref: node.ref }, { download: true }), node.name), [client]);
}
