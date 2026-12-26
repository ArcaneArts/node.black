// The app: who is signed in, the window, and which screen an address opens. The
// main app and every app for one job are this, with other drivers in it.

import { browserKeep, Client, ClientProvider, type Entry, hasPath, type Keep, nodeOf, type Part, partOf, pathOf, Problem, refOf, refToRecord, Unreachable, useAsk, useAskAll, useClient, useGoing, useList, useNode, type Wire } from '@node-black/client';
import { writing } from '@node-black/editor/small';
import { Broken, Caught, type Host, List, Loading, NotHere, Nothing, type OneApp, openCommandBar, type Person, type Place, type PlaceGroup, say, Screen, Section, Shell, Ui, useWidth, type Worn } from '@node-black/ui';
import { Bell, LayoutGrid, Search, Settings2, Share2, Trash2, UserRound, Waves } from 'lucide-react';
import { type ReactNode, Suspense, useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import { CallPage, DuringCall, RingingCalls } from './call/call.tsx';
import { isNotThere, useClosed } from './closed.ts';
import { useOwnColors } from './colors.tsx';
import { browserTab, type Device } from './device.ts';
import type { DriverWeb } from './driver.ts';
import { type Leads, readOther } from './elsewhere.ts';
import { FindBar } from './find/bar.tsx';
import { TALK } from './find/lines.ts';
import { useAppsBeside } from './apps-side.tsx';
import { usePlacesBeside } from './places-side.tsx';
import { SearchPage } from './find/page.tsx';
import type { Auth } from './sign-in/auth.ts';
import { withProof } from './sign-in/prove.tsx';
import { Notices, showQuiet } from './notices.tsx';
import { Closed, NodeScreen, useOfflineStrip } from './node-screen.tsx';
import { back, below, go, nameTop, over, readRoute, replace, toApp, toPath, toRef, useRoute, withQuery } from './route.ts';
import { browserSheet, load, SetupProvider, type ShareTo, type Tells, useAddress, useDevice, useGo, useHome, useKinds, useMe, useSetup, useVisit } from './setup.tsx';
import { Sharing } from './sharing/sharing.tsx';
import { NodeCard } from './embed/embed.tsx';
import { quickNode } from './quick/node-quick.tsx';
import { textHosts } from './text.tsx';
import { Trash } from './trash.tsx';
import { sendAllWaiting } from './text/together.ts';
import { Tree } from './tree/tree.tsx';

export interface AppProps {
  /** The line to the server. */
  wire: Wire;
  /** The ID of whoever is signed in. */
  me: string;
  /** For the ways to sign in, on somebody's own page. */
  auth?: Auth;
  onSignedOut?: (why?: string) => void;
  drivers: readonly DriverWeb[];
  /** The ID of an app, for a program that is only that one. */
  only?: string;
  keep?: Keep;
  device?: Device;
  /** Hears the colors of the page whenever they change, for whoever draws around
   * it, such as the bars of a phone. */
  onWear?: (worn: Worn) => void;
  titlebar?: 'browser' | 'mac';
  /** The address of the server, for links that somebody copies or sends. Left
   * out, that of this page. An app has to say it. */
  origin?: string;
  /** Opens the phone's own sheet for sending something. Left out, the one of the
   * browser on a phone. Null for none. */
  share?: ShareTo | null;
  /** Opens an address in another app of ours, and says whether that was there.
   * Left out where there are no others. */
  leads?: Leads;
  /** Whether a phone may show notices, and asking for it. */
  tells?: Tells;
  /** Hears how many notices of an app for one job are waiting, for the number on
   * its icon. */
  onWaiting?: (count: number) => void;
  /** For tests and pictures, which are always about the same moment. */
  now?: () => number;
  timeZone?: string;
  hour12?: boolean;
}

export function App({ wire, me, auth, onSignedOut, drivers, only, keep, device, onWear, titlebar = 'browser', origin = location.origin, share, leads, tells, onWaiting, now = Date.now, timeZone, hour12 }: AppProps) {
  const [here] = useState(() => device ?? browserTab());
  const [sheet] = useState(browserSheet);
  // The looks are small and wanted at the first press, so they come early.
  useEffect(() => {
    const timer = setTimeout(() => { for (const one of drivers.flatMap((each) => Object.values(each.kinds))) void one.look?.().catch(() => {}); }, 300);
    return () => clearTimeout(timer);
  }, [drivers]);
  // Whatever asks who it is, from whichever screen, gets its answer here.
  const sure = useMemo(() => (auth ? withProof(wire, auth) : wire), [wire, auth]);
  const client = useMemo(() => new Client({
    wire: sure, me, now, keep: keep ?? browserKeep(me),
    onProblem: (e) => {
      // They closed the question themselves.
      if (e instanceof Problem && e.prove) return;
      say(e instanceof Problem || e instanceof Unreachable ? e.message : `This did not work: ${e.message}`);
    },
    onUndone: ({ skipped }) => {
      const [first] = skipped;
      if (first) say(first.why.why === 'changed_since' ? `${first.name} was changed by ${first.why.who.user?.name ?? 'someone else'} since, so it stays` : `${first.name} could not be put back`);
    },
    onElsewhere: ({ name, above }) => {
      const folder = above.at(-1);
      say(`What you did offline is in ${!folder || folder.ref === `node:${me}` ? 'your own folder' : folder.name} now, called ${name}`);
    },
    onSignedOut: () => onSignedOut?.('You were signed out.'),
  }), [sure, me]);
  return (
    <ClientProvider client={client}>
      <SetupProvider drivers={drivers} device={here} only={only} auth={auth} origin={origin} share={share === undefined ? sheet : (share ?? undefined)} leads={leads} tells={tells} signedOut={(why) => onSignedOut?.(why)}>
        <Hosted onWear={onWear} now={now} timeZone={timeZone} hour12={hour12} titlebar={titlebar} onWaiting={onWaiting} />
      </SetupProvider>
    </ClientProvider>
  );
}

interface Around { titlebar: 'browser' | 'mac'; onWaiting: ((count: number) => void) | undefined }

function Hosted({ onWear, now, timeZone, hour12, ...around }: Around & { onWear: AppProps['onWear']; now: () => number; timeZone: string | undefined; hour12: boolean | undefined }) {
  const client = useClient();
  const device = useDevice();
  // Also those who were removed, because history still speaks of them.
  const { items: users } = useList('avatars', { gone: true });
  const visit = useVisit();
  const { origin, only } = useSetup();
  const home = useHome().to;
  const goTo = useGo();
  const words = useMemo(() => writing({ ...textHosts(client, undefined, visit, origin), Card: NodeCard }), [client, visit, origin]);
  const host = useMemo((): Host => {
    const people = new Map(users.map((one): [string, Person] => [one.id, { id: one.id, name: one.name, is: 'person', picture: one.picture ? client.wire.address({ ref: `node:${one.id}`, blob: one.picture }) : undefined }]));
    return { go: goTo, over, ...(only !== undefined && { back: (to) => back(to, home) }), href: (to) => readOther(to)?.address ?? to, me: client.me, now, timeZone, hour12, device: device.name, ...words, person: (id) => people.get(id) ?? { id, name: id || 'node.black', is: 'person' } };
  }, [client, users, now, timeZone, hour12, device.name, words, goTo, only, home]);
  const { ready, ...colors } = useOwnColors(onWear);
  return <Ui host={host} {...colors}>{ready ? <Whole {...around} /> : <Loading />}</Ui>;
}

/** A page of a driver with nothing around it, or else the window with all places. */
function Whole(around: Around) {
  const route = useRoute();
  const { drivers } = useSetup();
  const own = route.is === 'page' ? drivers.map((one) => one.pages?.[route.page]).find((one) => one !== undefined) : undefined;
  if (!own) return <Window {...around} />;
  const Own = load(own);
  return <Safe><Own /></Safe>;
}

/** Around a page. One that breaks says so, and going somewhere else works. */
function Safe({ children }: { children: ReactNode }) {
  useRoute();
  return <Caught on={location.pathname} broken={(wrong, again) => <Broken wrong={wrong} again={again} />}>{children}</Caught>;
}

function Window({ titlebar, onWaiting }: Around) {
  const client = useClient();
  const route = useRoute();
  const { only } = useSetup();
  const me = useMe();
  const { apps, leadOf } = useKinds();
  const address = useAddress();
  const device = useDevice();
  // Words from a page that was closed without a connection.
  useEffect(() => {
    const send = () => void sendAllWaiting(client);
    send();
    return client.wire.online.subscribe(send);
  }, [client]);
  const { data: usersFolder } = useNode(me ? me.users : null);
  // Somebody may give the organization another name while this is open.
  const called = me?.top.name;
  useEffect(() => { if (called) nameTop(called); }, [called]);
  const counts = useCounts();

  const mine: Place | undefined = me && { id: 'me', name: me.user.name, face: me.user.id, to: usersFolder && hasPath(usersFolder) ? toPath(`${pathOf(usersFolder)}/${me.user.handle}`) : toRef(`node:${me.user.id}`) };
  // Somebody who has only what was shared with them has no top.
  const top: Place | undefined = me && me.level !== null ? { id: 'tree', name: me.top.name, to: toPath('/'), icon: Waves } : undefined;
  const waiting = useWaiting();
  useEffect(() => { if (waiting !== undefined) onWaiting?.(waiting); }, [waiting, onWaiting]);
  // Nothing waits for somebody who signed out.
  useEffect(() => () => onWaiting?.(0), [onWaiting]);
  const notices: Place = { id: 'notices', name: 'Notices', to: '/notices', icon: Bell, count: waiting ?? 0, loud: true };
  const shared: Place = { id: 'shared', name: 'Shared with me', to: '/shared', icon: Share2 };
  // A phone has no sidebar.
  const isWide = useWidth() !== 'phone';
  const opened = useAppsBeside(isWide);
  const appPlaces = apps.map((one): Place => ({ id: `app-${one.id}`, name: one.name, icon: one.icon, to: toApp(one.id), ...counts.get(one.id), ...opened.of(one) }));
  const kept = useKept();
  // An app for one job is about that.
  const beside = usePlacesBeside(isWide && only === undefined);
  // An app for one job is the top itself, and what is in it is always there below.
  const { inside: own, ...alone } = appPlaces.find((one) => one.id === `app-${only}`) ?? {};
  const groups: PlaceGroup[] = only ? [{ places: own?.places ?? [], acts: own?.acts ?? [], few: true }, { places: [TRASH] }] : [
    { places: [shared, TRASH] },
    { name: 'Apps', places: appPlaces },
    ...beside.groups,
    { name: 'Always synced', places: kept.map((one): Place => ({ ...leadOf(one), id: `kept-${one.ref}`, name: one.name, to: address(one), sync: device.of(one.ref) })) },
  ];
  // The strip on a page says it too, and scrolls away with the page.
  const online = useSyncExternalStore(client.wire.online.subscribe, client.wire.online.get);
  const you = { person: mine, bell: notices, note: online ? undefined : 'Offline' };
  const tabs = only ? [] : [top ?? { ...shared, name: 'Shared' }, SEARCH, notices, { id: 'apps', name: 'Apps', to: '/apps', icon: LayoutGrid }, mine].filter((one) => one !== undefined);
  const atPlace = opened.at ?? beside.at ?? (route.is === 'app' ? `app-${route.app}` : route.is === 'page' ? route.page : mine && ((route.is === 'tree' && toPath(route.path).startsWith(mine.to)) || (route.is === 'node' && toRef(route.ref) === mine.to)) ? 'me' : only && route.is === 'tree' && route.path === '/' ? `app-${only}` : 'tree');
  const at = (only && own?.at) || atPlace;

  const home = useHome();
  const its = apps.find((one) => one.id === only);
  const one: OneApp | null = only === undefined ? null : {
    home,
    own: atPlace === `app-${only}`,
    places: [...(its?.seeks ? [] : [{ ...SEARCH, name: `Search ${home.name}` }]), notices],
    ...(mine && { person: { lead: mine, acts: [
      { id: 'me.account', label: 'Your avatar', icon: UserRound, does: () => go(mine.to) },
      { id: 'me.hear', label: 'What you hear about', icon: Bell, does: showQuiet },
      { id: 'me.trash', label: TRASH.name, icon: Trash2, does: () => go(TRASH.to) },
    ] } }),
    again: () => client.lookAgain(),
  };

  return (
    <Shell top={only ? (alone as Place) : top} groups={groups} you={you} tabs={tabs} one={one} at={at} titlebar={titlebar} onFind={openCommandBar} during={<DuringCall />}>
      <Safe><Suspense fallback={<Loading />}><Page /></Suspense></Safe>
      <FindBar />
      <RingingCalls />
      {route.query.has('share') && <Sharing key={route.query.get('share')} target={route.query.get('share') ?? ''} onClose={() => replace(withQuery(route.query, { share: null }))} />}
    </Shell>
  );
}

const SEARCH: Place = { id: 'search', name: 'Search', to: '/search', icon: Search };
const TRASH: Place = { id: 'trash', name: 'Trash', to: '/trash', icon: Trash2 };

/** How many notices somebody has not seen. An app for one job counts its own, up to
 * a hundred. Nothing while nobody knows. */
function useWaiting(): number | undefined {
  const { own } = useKinds();
  const me = useMe();
  const input = useMemo(() => (own ? { unseen: true, kinds: own, limit: 100 } : null), [own]);
  const { data } = useAsk('notices', input);
  return own ? data?.items.filter((one) => !one.seen).length : me?.unseen;
}

/** What stands beside the names of the apps, such as how much is unread. */
function useCounts(): ReadonlyMap<string, { count: number; loud: boolean }> {
  const { apps } = useKinds();
  const counting = useMemo(() => apps.filter((one) => one.count), [apps]);
  const found = useAskAll('find', counting.map((one) => one.finds));
  const nodes = useMemo(() => found.map((one) => one.data?.items ?? []), [found]);
  const refs = useMemo(() => [...new Set(nodes.flat().map((one) => one.ref))], [nodes]);
  const statuses = useAskAll('get_status', refs.map((ref) => ({ ref })));
  return useMemo(() => new Map(counting.map((app, i) => {
    const said = app.count?.((nodes[i] ?? []).flatMap((node) => {
      const status = statuses[refs.indexOf(node.ref)]?.data;
      return status ? [{ node, status }] : [];
    }));
    return [app.id, { count: said?.count ?? 0, loud: said?.loud ?? false }];
  })), [counting, nodes, refs, statuses]);
}

/** What this device always keeps, for the sidebar. */
function useKept(): readonly Entry[] {
  const kept = useAskAll('get', useDevice().kept().slice(0, 8).map((ref) => ({ ref })));
  const me = useMe();
  return useMemo(() => kept.flatMap(({ data }) => (data && data.ref !== `node:${me?.user.id}` ? [data] : [])), [kept, me]);
}

/** Which screen an address opens. */
function Page() {
  const route = useRoute();
  const { only } = useSetup();
  const me = useMe();
  const lost = route.is === 'tree' && route.path === '/' && !only && me?.level === null;
  // They came for what somebody shared, and their own folder is empty at first.
  useEffect(() => { if (lost) replace('/shared'); }, [lost]);
  if (lost) return <Loading />;
  if (route.is === 'tree') {
    // An app for one job begins with its job.
    if (only && route.path === '/') return <AppPage id={only} at="" open={undefined} />;
    // `?on=event/ev1` is a record in it.
    const [type, ...id] = (route.query.get('on') ?? '').split('/');
    return <At target={route.path} or={route.or} on={type && id.length > 0 ? { kind: 'record', type, id: id.join('/') } : WHOLE} />;
  }
  if (route.is === 'node') {
    const part = partOf(route.ref);
    if (part.kind === 'record' && part.type === TALK) return <AtTalk node={refOf(nodeOf(route.ref))} id={part.id} />;
    return part.kind === 'record' ? <At target={refOf(nodeOf(route.ref))} on={part} /> : <At target={route.ref} on={WHOLE} />;
  }
  if (route.is === 'app') return <AppPage key={route.app} id={route.app} at={route.at} open={route.query.get('open') ?? undefined} />;
  if (route.page === 'search') return <SearchPage />;
  if (route.page === 'shared') return <Shared />;
  if (route.page === 'notices') return <Notices />;
  if (route.page === 'call') return <CallPage />;
  if (route.page === 'trash') return <Trash />;
  if (route.page === 'apps') return <Apps />;
  if (route.page === 'settings') return <Settings />;
  return <Lost what={`/${route.page}`} />;
}

/** For a phone, which has no sidebar: whatever has no place in the bar at the
 * bottom. */
function Apps() {
  const { apps } = useKinds();
  const me = useMe();
  return (
    <Screen title="Apps">
      <List label="Apps" rows={apps.map((one) => ({ id: one.id, name: one.name, icon: one.icon, to: toApp(one.id) }))} />
      <Section><List label="More" rows={[{ id: 'shared', name: 'Shared with me', icon: Share2, to: '/shared' }, TRASH, ...(me?.level === 'admin' ? [{ id: 'settings', name: `Settings of ${me.top.name}`, icon: Settings2, to: '/settings' }] : [])]} /></Section>
    </Screen>
  );
}

function AppPage({ id, at, open }: { id: string; at: string; open: string | undefined }) {
  const { apps } = useKinds();
  const app = apps.find((one) => one.id === id);
  if (!app) return <Lost what={id} />;
  const Own = load(app.screen);
  return <Own at={at} open={open} />;
}

const organization = () => import('./organization.tsx');
function Settings() {
  const Own = load(organization);
  return <Own />;
}

const WHOLE: Part = { kind: 'node' };

/** A conversation, from a notice or a search. It opens beside what it is about. */
function AtTalk({ node, id }: { node: string; id: string }) {
  const address = useAddress();
  const { data: entry, error } = useNode(node);
  const { data, error: gone } = useAsk('comments', { ref: refToRecord(node, TALK, id) });
  const about = data?.items[0]?.ref;
  const to = entry && (data || gone) ? address(entry, { at: about ? partOf(about) : WHOLE, query: about && `comment=${encodeURIComponent(id)}` }) : undefined;
  useEffect(() => { if (to) replace(to); }, [to]);
  return error ? <At target={node} on={WHOLE} /> : <Frame title="Comment"><Loading /></Frame>;
}

/** Something in the tree, by path or ref. It stays on screen while it is
 * renamed or moved, and the address follows. What a driver lists in a node,
 * such as a file in a repository, is shown by the screen of that node. */
function At({ target, or, on }: { target: string; or?: string | undefined; on: Part }) {
  const client = useClient();
  const route = useRoute();
  const me = useMe();
  const address = useAddress();
  const { web } = useKinds();
  /** The node that is open and shows its own parts. */
  const home = useRef<{ ref: string; path: string } | null>(null);
  const inHome = home.current && below(target, home.current);
  const asked = home.current && inHome !== null ? home.current.ref : target;
  const { data: found, error } = useNode(asked);
  const last = useRef<{ target: string; ref: string } | null>(null);
  if (found) last.current = { target, ref: found.ref };
  const known = found ? null : last.current?.target === target ? last.current.ref : null;
  const { data: again, error: no } = useNode(known);
  // What is remembered bridges the moment of a rename. A no from the server ends
  // it, or a folder that was closed would look empty.
  const entry = found ?? again ?? (known && !(no instanceof Problem) ? client.entry(known) : undefined);
  const into = entry ? partOf(entry.ref) : WHOLE;
  const { data: holder, loading: asking } = useNode(entry && into.kind === 'path' ? refOf(nodeOf(entry.ref)) : null);
  const shows = holder && web(holder.kind)?.screen ? holder : undefined;
  const node = asking ? undefined : (shows ?? entry);
  const at: Part = inHome !== null ? { kind: 'path', path: inHome } : shows ? into : on;
  // Real children of a folder (including an avatar) have their own
  // screens. Only paths provided by a driver belong to its current screen.
  home.current = node && !node.holds_nodes && web(node.kind)?.screen ? { ref: node.ref, path: pathOf(node) } : null;
  const rest = new URLSearchParams(route.query);
  rest.delete('on');
  const to = node && address(node, { at, query: rest.toString().replace(/=(?=&|$)/g, '') });
  useEffect(() => {
    if (!node || !to || !me || to === `${location.pathname}${location.search}` || readRoute(to).is === 'app') return;
    // Only the path. What else is in the address stays as somebody wrote it.
    if (to.split('?')[0] === location.pathname) return;
    const next = readRoute(to);
    last.current = { target: next.is === 'tree' ? next.path : next.is === 'node' ? next.ref : target, ref: node.ref };
    replace(to);
  }, [node, to, me]);
  // The organization had another name when somebody kept this address.
  const before = or !== undefined && error !== undefined && isNotThere(error);
  useEffect(() => { if (before) replace(toPath(or, route.query.toString())); }, [before, or, route.query]);
  const isClosed = !node && error instanceof Problem && error.wrong.error === 'no_access';
  const closed = useClosed(isClosed ? asked : null);
  if (node) return <NodePage key={node.ref} node={node} at={at} />;
  if (isClosed) return closed ? <NodePage key={closed.ref} node={closed} at={WHOLE} /> : <Frame title={nameOf(target)}><Loading /></Frame>;
  if (before) return <Frame title={nameOf(target)}><Loading /></Frame>;
  if (error instanceof Unreachable) return <Frame title={nameOf(target)}><NotHere name={nameOf(target)} /></Frame>;
  // It would look as if somebody had removed it.
  if (error && !isNotThere(error)) return <Frame title={nameOf(target)}><Nothing title={`${nameOf(target)} cannot be shown right now`}>{error.message}</Nothing></Frame>;
  if (error) return <Lost what={target} />;
  return <Frame title={nameOf(target)}><Loading /></Frame>;
}
const nameOf = (target: string) => (target.startsWith('/') ? (target.split('/').at(-1) || 'Loading') : 'Loading');

function Frame({ title, children }: { title: string; children: ReactNode }) {
  return <Screen title={title} back={useHome()} strip={useOfflineStrip()}>{children}</Screen>;
}

/** The screen of a kind, or what everything without one gets. */
function NodePage({ node, at }: { node: Entry; at: Part }) {
  const { web, appOf, nameOf: called, shut, offersOf } = useKinds();
  const address = useAddress();
  const route = useRoute();
  const { only } = useSetup();
  const app = appOf(node.kind);
  const screen = web(node.kind)?.screen;
  // In an app for one job, what it is about opens in it.
  const own = only !== undefined && app?.id === only ? undefined : screen;
  const away = !own && app && node.level !== null && !route.query.has('files');
  useEffect(() => {
    if (away) replace(address(node, { at }));
  }, [away, node, at, address]);
  // A link has no page of its own. It is the way to something else.
  const leads = node.kind === 'link' ? node.link : null;
  useEffect(() => {
    if (leads) replace(toRef(leads));
  }, [leads]);
  if (away || leads) return <Frame title={node.name}><Loading /></Frame>;
  if (node.kind === 'link' && node.level !== null) return <NodeScreen node={node} panel={null}><Nothing title="This link leads nowhere now">What it led to was removed, or it is closed to you.</Nothing></NodeScreen>;
  const offer = at.kind === 'node' && offersOf(node).find((one) => route.query.has(one.id));
  if (offer) {
    const Offer = load(offer.page);
    return <Offer node={node} />;
  }
  // An avatar has a page and is also a folder. `?files` is the folder.
  if (own && !shut(node) && !route.query.has('files')) {
    const Own = load(own);
    return <Own node={node} at={at} />;
  }
  if (node.level === null) return <NodeScreen node={node} panel={null}><Closed node={node} /></NodeScreen>;
  if (node.holds_nodes) return <Tree node={node} />;
  return <NodeScreen node={node}><Nothing title={`${article(called(node), true)} cannot be shown here yet`}>Everything else works: sharing, comments, moving it, and what happened to it.</Nothing></NodeScreen>;
}
const article = (name: string, begins = false) => `${begins ? 'A' : 'a'}${/^[aeiou]/i.test(name) ? 'n' : ''} ${name === name.toUpperCase() ? name : name.toLowerCase()}`;

function Shared() {
  const { items, loading } = useList('shared', {});
  const { leadOf, nameOf: called } = useKinds();
  const address = useAddress();
  return (
    <Screen title="Shared with me" strip={useOfflineStrip()}>
      {loading ? <Loading /> : items.length === 0
        ? <Nothing title="Nothing yet">What people share with you shows up here, unless it is in a folder you can open already.</Nothing>
        : <List label="Shared with me" few={40} quick={({ id }) => quickNode(items.find((one) => one.ref === id))} rows={items.map((one) => ({ ...leadOf(one), id: one.ref, name: one.name, note: called(one), to: address(one) }))} />}
    </Screen>
  );
}

function Lost({ what }: { what: string }) {
  const { online } = useGoing();
  const { to, name } = useHome();
  return (
    <Frame title="Nothing here">
      <Nothing title={`There is nothing at ${what}`} act={{ label: `Go to ${name}`, does: () => go(to) }}>{online ? 'It may have been moved or removed, or it was never shared with you.' : 'It may be there once you are back online.'}</Nothing>
    </Frame>
  );
}
