// What every screen may ask about the app it is in: the kinds there are, how
// they look, and where things are.

import { type Client, type Entry, hasPath, type Kind, type Me, type Part, pathOf, refWith, type Status, useAsk, useClient } from '@node-black/client';
import { type Icon, copyText, type Lead, type Live, say, type Sync } from '@node-black/ui';
import { File, FileSymlink, Folder, FolderLock } from 'lucide-react';
import { type ComponentType, createContext, type ReactNode, useCallback, useContext, useMemo, useRef, useSyncExternalStore } from 'react';
import type { Device } from './device.ts';
import type { Auth } from './sign-in/auth.ts';
import type { AddressOf, AppWeb, DriverWeb, FileBody, FileOffer, KindWeb, Lazy } from './driver.ts';
import { goWith, type Leads } from './elsewhere.ts';
import { type Later, later } from './later.tsx';
import { go, toApp, toPath, toRef, toSearch, useInApp, useRoute } from './route.ts';
import { TextPage } from './text/lazy.tsx';

/** The phone's own sheet, for sending something to anybody. */
export type ShareTo = (what: { text?: string; url?: string }) => void;

/** What a phone says about notices while the app is closed. `ask` is before anybody
 * was asked. */
export interface Tells {
  may: () => Promise<'yes' | 'no' | 'ask'>;
  ask: () => Promise<'yes' | 'no' | 'ask'>;
}

interface Setup {
  drivers: readonly DriverWeb[];
  device: Device;
  /** Set in an app for one job. */
  only: string | undefined;
  /** Missing where somebody else looks after signing in. */
  auth: Auth | undefined;
  /** Where links lead that leave the app. */
  origin: string;
  share: ShareTo | undefined;
  /** Into another app of ours. Missing where there are none beside this one. */
  leads: Leads | undefined;
  /** Whether this phone may show notices, and asking for it. */
  tells: Tells | undefined;
  /** Everything here belongs to somebody who has just left. */
  signedOut: (why?: string) => void;
}
const Context = createContext<Setup | null>(null);

export function SetupProvider({ children, ...setup }: Setup & { children: ReactNode }) {
  const { drivers, device, only, auth, origin, share, leads, tells, signedOut } = setup;
  return <Context value={useMemo(() => ({ drivers, device, only, auth, origin, share, leads, tells, signedOut }), [drivers, device, only, auth, origin, share, leads, tells])}>{children}</Context>;
}
export function useSetup(): Setup {
  const setup = useContext(Context);
  if (!setup) throw new Error('This has to be inside <App>');
  return setup;
}

/** Whoever is signed in, and the top of the tree. */
export const useMe = (): Me | undefined => useAsk('me', {}).data;

const loaded = new WeakMap<object, unknown>();
/** Loads a screen once, however often it is shown. */
export function load<P extends object>(screen: Lazy<P>): Later<P> {
  const had = loaded.get(screen);
  // It was put there under this very screen, so it is of this type.
  if (had) return had as Later<P>;
  const made = later(screen);
  loaded.set(screen, made);
  return made;
}

/** Brings the pages that somebody may open next, one by one while nothing else goes
 * on. So the first visit to one is as quick as the next. */
export async function bringAhead(drivers: readonly DriverWeb[]): Promise<void> {
  const idle = () => new Promise<void>((go) => { if ('requestIdleCallback' in window) requestIdleCallback(() => go()); else setTimeout(go, 200); });
  await new Promise((go) => setTimeout(go, 1000));
  const apps = drivers.flatMap((one) => (one.apps ?? []).map((app) => load(app.screen)));
  const kinds = drivers.flatMap((one) => Object.values(one.kinds)).flatMap(({ screen, look }) => [...(screen ? [load(screen)] : []), ...(look ? [load(look)] : [])]);
  for (const one of new Set<{ ahead: () => Promise<void> }>([...apps, ...kinds, TextPage])) {
    await idle();
    await one.ahead();
  }
}

/** Whether the server has it. What is still being made or sent has no revision,
 * and there is nothing to ask about it. */
export const isMade = (node: Pick<Entry, 'ref' | 'rev' | 'level'>): boolean => node.rev !== null || node.level === null || node.ref.includes('/');

export interface Kinds {
  /** From the manifest, once it is known. */
  kind: (id: string) => Kind | undefined;
  /** `Calendar`. For a file, what its ending says. */
  nameOf: (node: Pick<Entry, 'kind' | 'name' | 'link'>) => string;
  web: (id: string) => KindWeb | undefined;
  leadOf: (node: Entry) => Lead;
  /** Only what somebody chose for it: a color, an emoji or a picture. For whoever draws
   * another icon than `leadOf`. */
  lookOf: (node: Entry) => Pick<Lead, 'shade' | 'sign'>;
  coverOf: (node: Entry) => string | undefined;
  /** What is going on with it, from what its driver reports. */
  nowOf: (node: Entry, status: Status | undefined) => Live | undefined;
  /** There is nothing to see for this person. */
  shut: (node: Pick<Entry, 'kind' | 'level'>) => boolean;
  /** The app that shows this kind. */
  appOf: (kind: string) => AppWeb | undefined;
  apps: readonly AppWeb[];
  /** In an app for one job, the kinds it is about: those of the driver that brings
   * it. Its bell, its search and its trash are only about them. */
  own: string[] | undefined;
  /** What a driver draws for a file with this name, in place of a preview. */
  viewerOf: (name: string) => ComponentType<FileBody> | undefined;
  /** What else can be made of a file. */
  offersOf: (node: Pick<Entry, 'kind' | 'name' | 'level' | 'ref'>) => readonly FileOffer[];
}

const ENDINGS: Readonly<Record<string, string>> = {
  md: 'Document', rtf: 'Document', txt: 'Text', pdf: 'PDF', png: 'Picture', jpg: 'Picture', jpeg: 'Picture', gif: 'Picture', webp: 'Picture', heic: 'Picture', svg: 'Drawing',
  mp4: 'Video', mov: 'Video', webm: 'Video', mp3: 'Audio', wav: 'Audio', m4a: 'Audio', flac: 'Audio', csv: 'Table', xlsx: 'Spreadsheet', docx: 'Word file', pptx: 'Slides', zip: 'Archive', ics: 'Event', eml: 'Message', vcf: 'Contact',
};
export const endingOf = (name: string): string => (name.lastIndexOf('.') > 0 ? name.slice(name.lastIndexOf('.') + 1).toLowerCase() : '');

/** What somebody chose for a node. */
function lookOf(client: Client, { ref, look }: Entry): Pick<Lead, 'shade' | 'sign'> {
  const { color, emoji, picture } = look ?? {};
  const sign = emoji ? { emoji } : picture ? { picture: client.wire.address({ ref, blob: picture }) } : undefined;
  return { ...(color && { shade: color }), ...(sign && { sign }) };
}
/** The icon of its kind, with that. A folder is full or empty. Of some nobody knows, and
 * hardly any are empty. */
export const iconOf = (client: Client, node: Entry, icon: Icon): Lead => ({ icon, ...(icon === Folder && { folder: node.filled === false ? 'empty' : 'filled' }), ...lookOf(client, node) });

/** How every kind of node looks. */
export function useKinds(): Kinds {
  const { drivers, only } = useSetup();
  const client = useClient();
  const { data: manifests } = useAsk('kinds', {});
  return useMemo(() => {
    const kinds = new Map((manifests ?? []).flatMap((one) => one.kinds.map((kind) => [kind.id, kind] as const)));
    const webs = new Map(drivers.flatMap((one) => Object.entries(one.kinds)));
    const apps = drivers.flatMap((one) => one.apps ?? []);
    const files = new Map(drivers.flatMap((one) => Object.entries(one.files ?? {})).flatMap(([endings, body]) => endings.split(' ').map((ending) => [ending, body] as const)));
    const kind = (id: string) => kinds.get(id);
    const addressOf = (node: Entry): AddressOf => ({ rev, below } = {}) => client.wire.address({ ref: below ? `${node.ref}/${below}` : node.ref, rev });
    /** A link to a picture shows it, as in an album. */
    const ofLink = <T,>(node: Entry, draw: ((node: Entry, address: AddressOf) => T | undefined) | undefined): T | undefined => {
      if (!node.link || node.link.includes('#') || !isMade(node)) return undefined;
      const there = { ...node, kind: 'file', ref: node.link, link: null };
      return draw?.(there, addressOf(there));
    };
    const chosen = (node: Entry) => lookOf(client, node);
    return {
      kind,
      lookOf: chosen,
      apps,
      own: only === undefined ? undefined : Object.keys(drivers.find((one) => one.apps?.some((app) => app.id === only))?.kinds ?? {}),
      web: (id) => webs.get(id),
      viewerOf: (name) => {
        const body = files.get(endingOf(name));
        return body && load(body);
      },
      // Not of a file in an archive, which nobody stored by itself.
      offersOf: (node) => (node.kind === 'file' && node.level !== null && !node.ref.includes('/') ? drivers.flatMap((one) => one.offers ?? []).filter((one) => one.fits(node.name)) : []),
      shut: (node) => node.level === null && !webs.get(node.kind)?.open,
      nameOf: (node) => {
        const said = kind(node.kind)?.name ?? node.kind;
        return node.kind === 'file' ? (ENDINGS[endingOf(node.name)] ?? 'File') : said.slice(0, 1).toUpperCase() + said.slice(1);
      },
      leadOf: (node) => {
        const web = webs.get(node.kind);
        if (node.level === null && !web?.open) return { icon: FolderLock };
        const own = chosen(node);
        const lead = isMade(node) ? web?.lead?.(node, addressOf(node)) : undefined;
        if (lead) return { ...lead, ...own };
        const there = ofLink(node, webs.get('file')?.lead);
        // If it cannot be opened or is no picture, the sign of a link takes its place.
        if (there) return { ...there, icon: FileSymlink, ...own };
        const icon = node.kind === 'link' ? FileSymlink : (web?.iconOf?.(node) ?? web?.icon ?? (node.holds_nodes ? Folder : File));
        return iconOf(client, node, icon);
      },
      // Whoever gave it a sign wants to see that.
      coverOf: (node) => (node.level === null || !isMade(node) || node.look?.emoji || node.look?.picture ? undefined : (webs.get(node.kind)?.cover?.(node, addressOf(node)) ?? ofLink(node, webs.get('file')?.cover))),
      nowOf: (node, status) => {
        if (!status) return undefined;
        const { health } = status;
        const said = webs.get(node.kind)?.now?.(status, node);
        if (said) return said;
        if (health === 'fine') return undefined;
        if ('working' in health) return { tone: 'moving', text: health.working.what };
        // With a way to fix it, somebody has to decide. Without one it is broken.
        return { tone: health.stuck.fix ? 'attention' : 'trouble', text: health.stuck.why };
      },
      appOf: (id) => apps.find(({ finds }) => ('kind' in finds ? finds.kind === id : kind(id)?.provides.some((one) => one.shape === finds.shape))),
    };
  }, [drivers, only, manifests, client]);
}

const WHOLE: Part = { kind: 'node' };

/** Where a node opens, or with `at` a part of it. Something below a folder that this person cannot see has
 * no path for them, so it is reached by its ref. */
export function useAddress(): (node: Pick<Entry, 'ref' | 'above' | 'name' | 'kind'> & { link?: string | null }, more?: { query?: string | undefined; at?: Part | undefined }) => string {
  const { appOf, web } = useKinds();
  const { only } = useSetup();
  const inApp = useInApp();
  return useMemo(() => (node, { query = '', at = WHOLE } = {}) => {
    // A link is the way to something else, and not a place.
    if (node.link && at.kind === 'node') return toRef(node.link);
    // In an app, what it is about opens in it and not by itself. The sidebar shows
    // each of them below the app, so going to one must not leave that.
    const app = appOf(node.kind);
    const own = only !== undefined ? app?.id === only : app?.beside && app.id === inApp;
    if (app && (own || (only === undefined && !web(node.kind)?.screen))) return `${toApp(app.id)}?open=${encodeURIComponent(at.kind === 'node' ? node.ref : refWith(node.ref, at))}${query && `&${query}`}`;
    if (!hasPath(node)) return `${toRef(at.kind === 'node' ? node.ref : refWith(node.ref, at))}${query && `?${query}`}`;
    const path = pathOf(node);
    if (at.kind === 'path') return toPath(`${path}/${at.path}`, query);
    const on = at.kind === 'record' ? `on=${encodeURIComponent(at.type)}/${encodeURIComponent(at.id)}` : '';
    return toPath(path, [on, query].filter(Boolean).join('&'));
  }, [appOf, web, only, inApp]);
}

/** Where a link to a node leads. An app shows what is of its own kind itself, so
 * going from one note to the next does not leave the notes. Anything else opens
 * at its own address. */
export function useWay(): (ref: string, kind: string | undefined) => string {
  const { appOf } = useKinds();
  const { only } = useSetup();
  const route = useRoute();
  const here = only ?? (route.is === 'app' ? route.app : undefined);
  return useCallback((ref, kind) => (here !== undefined && kind !== undefined && appOf(kind)?.id === here ? `${toApp(here)}?open=${encodeURIComponent(ref)}` : toRef(ref)), [appOf, here]);
}

/** The first page: the top of the tree, or the app if it is for one job. */
export function useHome(): { to: string; name: string } {
  const { apps } = useKinds();
  const { only } = useSetup();
  return useMemo(() => (only === undefined ? { to: toPath('/'), name: 'the top' } : { to: toApp(only), name: apps.find((one) => one.id === only)?.name ?? 'the start' }), [apps, only]);
}

/** Goes to an address, also one that is for another app. */
export function useGo(): (to: string) => void {
  const { leads } = useSetup();
  return useMemo(() => goWith(leads), [leads]);
}

/** For the list of an app that has its own field for searching: goes on with the
 * same words in everything. Null in the app with everything, which has a search for
 * that. */
export function useEverywhere(): ((text: string) => void) | null {
  const { only } = useSetup();
  return useMemo(() => (only === undefined ? null : (text) => go(toSearch(text.trim(), null, true))), [only]);
}

/** Follows a link to a node. The same function for as long as it is on screen. */
export function useVisit(): (ref: string) => void {
  const client = useClient();
  const way = useWay();
  const now = useRef(way);
  now.current = way;
  return useCallback((ref) => {
    const known = client.entry(ref);
    if (known) go(now.current(ref, known.kind));
    else void client.ask('get', { ref }).catch(() => undefined).then((node) => go(now.current(ref, node?.kind)));
  }, [client]);
}

export interface Links {
  /** An address in here as a link that works anywhere: `links.to(toRef(ref))`.
   * In an app for a phone, the page has another address than the server. */
  to: (address: string) => string;
  /** Copies such a link, and says so. */
  copy: (address: string, said?: string) => void;
  /** Hands it to the sheet of the phone. Missing where there is none, and then
   * the entry in the menu is left out. */
  send: ((address: string, name: string) => void) | undefined;
}

/** Links that leave the app. */
export function useLinks(): Links {
  const { origin, share } = useSetup();
  return useMemo(() => {
    const to = (address: string) => new URL(address, origin).href;
    return {
      to,
      copy: (address, said = 'Link copied') => { void copyText(to(address)).then((worked) => say(worked ? said : `This browser does not let us copy it: ${to(address)}`)); },
      send: share && ((address, name) => share({ text: name, url: to(address) })),
    };
  }, [origin, share]);
}

/** A phone's browser has that sheet too. On a computer, copying is what people
 * know. */
export const browserSheet = (): ShareTo | undefined => (typeof navigator !== 'undefined' && 'share' in navigator && matchMedia('(pointer: coarse)').matches ? (what) => { navigator.share(what).catch(() => {}); } : undefined);

/** Where things are on this device, and what keeps them. */
export function useDevice(): Device {
  const { device } = useSetup();
  useSyncExternalStore(device.subscribe, device.round);
  return device;
}
export const useSync = (ref: string): Sync | undefined => useDevice().of(ref);
