// The frame around any node: its path, who has it, what can be done, comments,
// and what to show when it cannot be opened. A driver fills the middle.

import { type Entry, nodeOf, type Part, partOf, refInto, refOf, refToRecord, type Said, type Thread, useAsk, useClient, useGoing, useHere, useList } from '@node-black/client';
import { Act, type Acts, Comments, type ComposeHandle, type Did, Feed, Keep, type Lead, NoAccess, NotHere, Offline, type Panel, type PathPart, People, type Remark, say, Screen, Strip, type Talk, Text, useWords } from '@node-black/ui';
import { MessageSquare } from 'lucide-react';
import { type ReactNode, type Ref, useCallback, useMemo, useState } from 'react';
import { UNNAMED } from './closed.ts';
import { TALK } from './find/lines.ts';
import { useNodeActs } from './node-acts.tsx';
import { useBeingAt } from './places-side.tsx';
import { suggestIn } from './places.tsx';
import { go, toRef, useRoute, withQuery } from './route.ts';
import { Meanwhile } from './later.tsx';
import { load, useAddress, useDevice, useKinds, useMe } from './setup.tsx';
import { sentence } from './tree/now.ts';

/** The path of a node, each part ready to be pressed. A path in the node goes
 * on after it. */
export function usePath(node: Entry, at?: Part): readonly PathPart[] {
  const address = useAddress();
  const { web } = useKinds();
  const path = at?.kind === 'path' ? at.path : '';
  return useMemo(() => {
    const above = node.above.map((one) => ({ id: one.ref, name: one.name, to: address({ ...one, above: node.above.slice(0, node.above.indexOf(one)), kind: 'folder' }) }));
    const names = path === '' ? [] : path.split('/');
    const below = names.map((name, i) => {
      const part = names.slice(0, i + 1).join('/');
      return { id: refInto(node.ref, part), name, to: address(node, { at: { kind: 'path', path: part } }) };
    });
    const unsaid = web(node.kind)?.unsaid;
    return [...above, { id: node.ref, name: node.name, to: address(node) }, ...below.filter((_, i) => !unsaid?.(names, i))];
  }, [node, address, web, path]);
}

/** A sentence from the core or a driver, with the values in their places. */
export function useSaid(): (said: Said) => string {
  const { moment, day, fromDate } = useWords();
  // Also those who were removed, because history still speaks of them.
  const { items: users } = useList('avatars', { gone: true });
  return useCallback((said) => {
    const words = said.text.replace(/\{(\w+)\}/g, (_, name: string) => {
      const value = said.values[name];
      if (value === undefined || value === null) return name;
      if (said.holds[name] === 'time' && typeof value === 'number') return moment(value);
      if (said.holds[name] === 'date' && typeof value === 'string') { const at = fromDate(value); return at === null ? value : day(at); }
      if (said.holds[name] === 'user') return users.find((one) => one.id === value)?.name ?? 'somebody';
      return String(value);
    });
    return said.who ? `${said.who.user?.name ?? said.who.name ?? 'Somebody'} ${words}` : words;
  }, [moment, day, fromDate, users]);
}

/** In a folder, "changed it" does not say what. The name takes the place of the
 * "it", or stands below where there is none. */
export function naming(all: readonly Said[], name: string): { text: readonly Said[]; about: string | undefined } {
  const at = all.findIndex((one) => /\bit\b/.test(one.text));
  if (at < 0) return { text: all, about: all.some((one) => Object.values(one.values).includes(name)) ? undefined : name };
  return { text: all.map((one, i) => (i === at ? { ...one, text: one.text.replace(/\bit\b/, '{its_name}'), values: { ...one.values, its_name: name } } : one)), about: undefined };
}

/** Whoever has a node has everything its driver lists in it. */
const homeOf = (node: Entry) => refOf(nodeOf(node.ref));

/** What happened to a node lately, and everything in it. Of one thing that a
 * driver lists, nobody keeps that. */
export function Lately({ node, most }: { node: Entry; most?: number }) {
  const said = useSaid();
  const { items } = useList('activity', partOf(node.ref).kind === 'node' ? { under: node.ref, limit: 20 } : null);
  const me = useMe();
  // One line for each person, however many windows they have open.
  const here = (useAsk('here', { ref: node.ref }).data ?? []).filter((one, i, all) => one.user.id !== me?.user.id && all.findIndex((each) => each.user.id === one.user.id) === i);
  const happened = useMemo((): Did[] => [
    ...here.map((one) => ({ id: one.screen, who: one.user.id, did: 'is here', at: one.since, now: true })),
    ...items.map((one, i): Did => {
      const its = { id: `${one.change ?? 'said'}-${one.at}-${i}`, who: one.who.user?.id ?? (one.who.name ? { name: one.who.name } : ''), through: one.who.through?.name, at: one.at };
      if (one.ref === node.ref) return { ...its, did: one.said.map(said).join(', ') };
      const { text, about } = naming(one.said, one.name);
      return { ...its, did: text.map(said).join(', '), about, to: toRef(one.ref) };
    }),
  ], [items, here, said, node.ref]);
  return <Feed happened={happened} {...(most !== undefined && { most })} />;
}

/** Who has a node, by face and name. Opens sharing. */
export function WhoHas({ node }: { node: Entry }) {
  const { data } = useAsk('get_access', { ref: homeOf(node) });
  const me = useMe();
  const here = (useAsk('here', { ref: node.ref }).data ?? []).filter((one) => one.user.id !== me?.user.id);
  const { query } = useRoute();
  return <People who={(data?.users ?? []).map((one) => one.user.id)} here={here.map((one) => one.user.id)} none="Only its owner" onPress={() => go(withQuery(query, { share: homeOf(node) }))} />;
}

/** Where a node is on this device, and the switch that keeps it. Nothing where
 * nothing can be kept. */
export function KeepHere({ node }: { node: Entry }) {
  const device = useDevice();
  const sync = device.of(node.ref);
  if (!sync || !device.keep) return null;
  return <Keep sync={sync} onKeep={(always) => device.keep?.(node.ref, always ? 'always' : 'here')} />;
}

/** What somebody said, as `Comments` shows it. */
export const remarkOf = ({ id, who, at, text }: Thread['remarks'][number]): Remark => ({ id, who: who.user?.id ?? '', through: who.through?.name, at, text });

/** The conversations about a node, or about one thing in it, that are not done.
 * And the one somebody came for, such as from a search, even if it is. */
export function useThreads(ref: string): readonly Thread[] {
  const { items, loading } = useList('comments', { ref });
  const came = useRoute().query.get('comment');
  const missing = came !== null && !loading && !items.some((one) => one.id === came);
  const { data } = useAsk('comments', missing ? { ref: refToRecord(ref, TALK, came) } : null);
  return useMemo(() => (missing && data ? [...items, ...data.items.filter((one) => one.ref === ref)] : items), [items, missing, data, ref]);
}

/** The same, ready to be shown. */
export function useTalks(ref: string): readonly Talk[] {
  const items = useThreads(ref);
  return useMemo(() => items.flatMap((one): Talk[] => {
    const [first, ...rest] = one.remarks.map(remarkOf);
    const place = one.place as { quote?: unknown } | null;
    return first ? [{ id: one.id, remarks: [first, ...rest], quote: typeof place?.quote === 'string' ? place.quote : undefined, to: one.ref === ref || place?.quote ? undefined : toRef(one.ref) }] : [];
  }), [items, ref]);
}

/** The panel every node can have. */
export function NodeComments({ node, about = node.ref, talks: given, chosen: held, onChoose, place, onWritten, tools, ref }: {
  node: Entry;
  /** The ref of one thing in it, if they are about that. */
  about?: string;
  /** With more in them than the words, such as the version they are about. */
  talks?: readonly Talk[];
  chosen?: string | null;
  onChoose?: (id: string | null) => void;
  /** What a new one points at. `value` is kept as it is, and only the screens of
   * this kind have to understand it. */
  place?: { value: unknown; shown: ReactNode; onNot: () => void } | null;
  onWritten?: () => void;
  /** Beside the field, such as a button to point at something. */
  tools?: ReactNode;
  ref?: Ref<ComposeHandle>;
}) {
  const client = useClient();
  const found = useTalks(about);
  const { online } = useGoing();
  const talks = given ?? found;
  const [own, setOwn] = useState<string | null>(useRoute().query.get('comment'));
  const [chosen, setChosen] = [held === undefined ? own : held, onChoose ?? setOwn];
  const { admins } = useAdmins(node);
  return (
    <Comments
      talks={talks} chosen={chosen} onChoose={setChosen}
      onWrite={(text) => {
        const it = client.do('comment', { ref: about, text, ...(place && { place: place.value }) });
        say(online ? 'Comment added' : 'It goes out when you are back online', it.undo);
        onWritten?.();
      }}
      onReply={(thread, text) => client.do('comment', { ref: about, thread, text })}
      onDone={(thread) => say('Comment done', client.do('resolve', { ref: about, thread, on: true }).undo)}
      {...(place && { about: place.shown, onNotAbout: place.onNot })} {...(tools && { tools })} {...(ref && { ref })}
      not={node.level === 'read' ? <><Text quiet>You can read this. Commenting needs Write.</Text><Act plain do={{ label: admins.length === 1 ? 'Ask' : 'Ask them', does: () => { client.do('ask_access', { ref: node.ref, level: 'write' }); } }} /></> : undefined}
    />
  );
}

export function useAdmins(node: Entry): { admins: readonly string[] } {
  const { data } = useAsk('get_access', node.level === null ? null : { ref: homeOf(node) });
  return { admins: (data?.users ?? []).filter((one) => one.level === 'admin').map((one) => one.user.id) };
}

/** The strip at the top while there is no connection. */
export function useOfflineStrip(): ReactNode {
  const { online, since, moving } = useGoing();
  if (online) return null;
  const waiting = moving.filter((one) => one.waiting).length;
  return <Offline since={since}>{waiting === 0 ? null : waiting === 1 ? 'One change goes out when you are back.' : `${waiting} changes go out when you are back.`}</Offline>;
}

/** What there is to know about something on another server before somebody changes
 * it: that nobody gets through, or that nothing here can be taken back. */
function AwayStrip({ node }: { node: Entry }) {
  const { web } = useKinds();
  const { ago } = useWords();
  const { away } = node;
  // The folder that was connected knows more, for those who may hear it.
  const { data: status } = useAsk('get_status', away?.trouble && node.holds_nodes ? { ref: node.ref } : null);
  if (!away) return null;
  if (away.trouble) {
    const why = status && typeof status.health === 'object' && 'stuck' in status.health ? status.health.stuck.why : away.trouble;
    const fix = node.level === 'admin' ? web(node.kind)?.fix : undefined;
    return (
      <Strip tone="trouble" title={sentence(why)} act={fix && { label: fix.label, does: () => fix.does(node) }}>
        {node.holds_nodes ? <>{away.looked ? `This is how it looked ${ago(away.looked)}. ` : ''}What you change is kept here and goes over later.</> : away.waiting ? 'Your change is safe here, and goes over as soon as it can.' : null}
      </Strip>
    );
  }
  if (away.no_way_back && node.level !== 'read') return <Strip tone="quiet">There is no room for a copy of this file, so a change to it cannot be taken back.</Strip>;
  return null;
}

/** A page for one node. Start every kind's screen from this:
 * `<NodeScreen node={node} main={…}>…</NodeScreen>` */
export function NodeScreen({ node, at, title, lead, back, main, tools, acts, panel, foot, strip, room = 'normal', here = true, place = null, people = true, children }: {
  node: Entry;
  /** Which part of it, as the screen of the kind got it. A path is shown after
   * the path of the node, and Back goes up in it. */
  at?: Part;
  /** Shown instead of the path, in an app where the way to it is a list. Give it
   * a `back` to that list. */
  title?: string;
  /** What stands before the title. */
  lead?: Lead;
  back?: { to: string; name: string };
  /** The one thing people come here to do. */
  main?: ReactNode;
  tools?: ReactNode;
  /** More for the menu, before the actions every node has. */
  acts?: Acts<Entry>;
  /** Comments, if left out. Null for none. */
  panel?: Panel | null;
  foot?: ReactNode;
  strip?: ReactNode;
  room?: 'normal' | 'reading' | 'full';
  /** Says to others that this person is looking at it. */
  here?: boolean;
  /** Where in it they are, or what they do there, for the others. */
  place?: unknown;
  /** The faces of everyone who has access. */
  people?: boolean;
  children: ReactNode;
}) {
  const client = useClient();
  const way = usePath(node, at);
  const all = useNodeActs();
  const { query } = useRoute();
  const { nameOf, web, offersOf, leadOf } = useKinds();
  // What somebody gave a color or a sign has it here too. Not a record or a file in it.
  const looks = node.look !== null && node.level !== null && (at === undefined || at.kind === 'node');
  const path = useMemo(() => (looks ? way.map((one, i) => (i === way.length - 1 ? { ...one, lead: leadOf(node) } : one)) : way), [way, looks, leadOf, node]);
  const me = useMe();
  const { online } = useGoing();
  const offline = useOfflineStrip();
  const { data: access } = useAsk('get_access', node.level === null ? null : { ref: homeOf(node) });
  const others = useHere(here && node.level !== null ? node.ref : null, place);
  useBeingAt(here && node.level !== null && node.trashed === null ? node.ref : null);
  const talks = useTalks(node.ref);
  const address = useAddress();
  const up = path.at(-2);
  const suggest = useMemo(() => suggestIn(client), [client]);
  // Such as an avatar, which says who it is to anyone.
  const closed = node.level === null && !web(node.kind)?.open;
  // Somebody came for a comment. On a narrow screen those are behind a button.
  const [open, setOpen] = useState<boolean | undefined>(query.has('comment') || undefined);
  const mine: Panel | undefined = panel === null || closed ? undefined : (panel ?? {
    name: 'Comments', icon: MessageSquare, count: talks.length, onOpen: setOpen, ...(open !== undefined && { open }),
    children: <><NodeComments node={node} /><Lately node={node} most={4} /><KeepHere node={node} /><WhoHas node={node} /></>,
  });
  // Only on the page of the file itself, and not on the one it leads to.
  const offers = !node.trashed && (at === undefined || at.kind === 'node') && offersOf(node).filter((one) => !query.has(one.id)).map((one) => {
    const Offer = load(one.strip);
    return <Meanwhile key={one.id} value={null}><Offer node={node} /></Meanwhile>;
  });
  return (
    <Screen
      path={path} suggest={suggest} {...(title !== undefined && { title })} {...(lead && { lead })} back={back ?? (up ? { to: up.to, name: up.name } : undefined)}
      who={closed || !people || node.level === null ? undefined : { ids: (access?.users ?? []).map((one) => one.user.id), here: online ? [...new Set(others.map((one) => one.user.id).filter((id) => id !== me?.user.id))] : [], onPress: () => go(withQuery(query, { share: node.ref })) }}
      acts={[...(acts ?? []), ...(acts?.length ? ['-' as const] : []), ...all.filter((one) => one === '-' || (one.id !== 'node.open' && !(at?.kind === 'path' && one.id === 'node.rename')))]} on={node}
      {...(tools !== undefined && { tools })} {...(main !== undefined && !closed && { main })}
      strip={<>{offline}{node.trashed && <Strip title={`This ${nameOf(node).toLowerCase()} is in the trash.`} act={{ label: 'Put back', does: () => { client.do('restore', { ref: node.ref }, { onDone: (back) => go(address(back)) }); } }} />}{!closed && <AwayStrip node={node} />}{strip}{offers}</>}
      panel={mine} foot={closed ? undefined : foot} room={room}
    >
      {closed ? <Closed node={node} /> : children}
    </Screen>
  );
}

/** For something that can be seen and not opened. */
export function Closed({ node }: { node: Entry }) {
  const client = useClient();
  // Only its folder can say who decides, and only to someone who can open that.
  const { data } = useAsk('get_access', node.above.length > 0 ? { ref: node.above.at(-1)?.ref ?? '' } : null);
  return <NoAccess name={node.name === UNNAMED ? 'this' : node.name} admins={(data?.users ?? []).filter((one) => one.level === 'admin').map((one) => one.user.id)} onAsk={() => client.do('ask_access', { ref: node.ref })} />;
}

export { NotHere };
