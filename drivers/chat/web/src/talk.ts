// A channel on screen: a few hundred messages around wherever somebody reads,
// however long it is.

import { type Entry, type NodeRecord, Problem, refToRecord, useAsk, useAskAll, useClient, useGoing, useNode, useRecords, type State } from '@node-black/client';
import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import { blockQuery, blocksIn, firstNew, kept, LAST, LATER, type Later, newThreads, newer, older, readLater, readSaid, readSigns, repliesQuery, type Said, shows, type Sign, signsOf, signsQuery, startAt, type Stretch } from './model.ts';
import { outboxOf, shown, type Shown } from './outbox.ts';

const records = (state: State<{ items: NodeRecord[] }>): readonly NodeRecord[] => state.data?.items ?? [];

export interface Talk {
  /** Everything that can be seen, in order. */
  said: readonly Said[];
  signs: ReadonlyMap<string, readonly Sign[]>;
  /** On their way, after all of it. */
  outs: readonly Shown[];
  /** Nothing to show yet. */
  loading: boolean;
  /** It was never on this device, and there is no connection. */
  error: Error | undefined;
  /** The number of the newest message. */
  last: number;
  older: (() => void) | undefined;
  newer: (() => void) | undefined;
  toEnd: () => void;
  /** Brings the messages around a number. */
  to: (line: number) => void;
}

/** What is on its way in a channel, or in one thread of it. */
function useOuts(ref: string, thread: string | undefined, all: readonly NodeRecord[]): readonly Shown[] {
  const box = outboxOf(useClient());
  const { moving, online } = useGoing();
  const outs = useSyncExternalStore(box.subscribe, () => box.of(ref));
  const ids = useMemo(() => new Set(all.map((one) => one.id)), [all]);
  useEffect(() => box.adopt(ref, moving), [box, ref, moving]);
  useEffect(() => box.arrived(ref, (id) => ids.has(id)), [box, ref, ids, outs]);
  return useMemo(() => shown(outs, ref, moving, thread, (id) => ids.has(id), box.isBringing, online), [box, outs, ref, moving, thread, ids, online]);
}

/** The channel itself. `begin` is where to start: a number, the end, or null
 * while that is not known. */
export function useTalk(ref: string, begin: number | 'end' | null): Talk {
  const newest = useRecords(ref, LAST);
  const last = Number(newest.records[0]?.fields.line ?? 0);
  const [chosen, setChosen] = useState<Stretch | null>(null);
  const first = useMemo(() => (begin === null || newest.loading ? null : startAt(begin, last)), [begin, newest.loading]);
  const stretch = chosen ? kept(chosen, last) : first && kept(first, last);
  const now = useRef({ stretch, last });
  now.current = { stretch, last };
  const change = useCallback((to: (stretch: Stretch, last: number) => Stretch) => {
    const { stretch: at, last: end } = now.current;
    if (at) setChosen(to(at, end));
  }, []);

  const blocks = stretch ? blocksIn(stretch, last) : [];
  const found = useAskAll('query', blocks.map((block) => ({ ref, query: blockQuery(block) })));
  const liked = useAskAll('query', blocks.map((block) => ({ ref, query: signsQuery(block) })));
  const all = useMemo(() => found.flatMap(records), [found]);
  const said = useMemo(() => all.map(readSaid).filter(shows), [all]);
  const signs = useMemo(() => readSigns(liked.flatMap(records)), [liked]);

  // Replies take numbers too, so a block can have nothing to show. Then the next
  // one is asked for at once, because nobody can scroll to it.
  const empty = (state: State<{ items: NodeRecord[] }> | undefined) => state?.data !== undefined && !records(state).map(readSaid).some(shows);
  const [topEmpty, endEmpty] = [empty(found[0]), empty(found.at(-1))];
  const from = stretch?.from ?? 0;
  const to = stretch?.to ?? 'end';
  useEffect(() => { if (topEmpty && from > 0) change(older); }, [topEmpty, from, change]);
  useEffect(() => { if (endEmpty && to !== 'end') change(newer); }, [endEmpty, to, change]);

  const outs = useOuts(ref, undefined, all);
  const up = useCallback(() => change(older), [change]);
  const down = useCallback(() => change(newer), [change]);
  const waiting = found.some((one) => one.loading);
  return {
    said, signs, last,
    outs: to === 'end' ? outs : [],
    loading: newest.loading || stretch === null || (waiting && said.length === 0),
    error: newest.error && newest.records.length === 0 ? newest.error : said.length === 0 ? found.find((one) => one.error && !one.data)?.error : undefined,
    older: from > 0 ? up : undefined,
    newer: to === 'end' ? undefined : down,
    toEnd: useCallback(() => setChosen(startAt('end', now.current.last)), []),
    to: useCallback((line) => setChosen(startAt(line, now.current.last)), []),
  };
}

const STEP = 100;
/** What this person will send later, in the order it goes out. What could not be
 * sent comes first. */
export function useLaters(ref: string, thread?: string): readonly Later[] {
  const { records } = useRecords(ref, LATER);
  return useMemo(() => records.map(readLater).filter((one) => one.thread === thread).sort((a, b) => (a.at ?? 0) - (b.at ?? 0)), [records, thread]);
}

/** Where files go that somebody brings: the folder the channel is in, if they may
 * put something there. Otherwise they stay with the message, as between a few
 * people. */
export function useFolder(node: Entry): string | null {
  const folder = node.kind === 'direct' ? undefined : node.above.at(-1);
  const { data } = useNode(folder?.ref ?? null);
  return data && data.holds_nodes && (data.level === 'write' || data.level === 'admin') ? data.ref : null;
}

/** One thread: the message it hangs from, and what was said in it. */
export function useThread(ref: string, root: string): Omit<Talk, 'last' | 'newer' | 'toEnd' | 'to'> & { root: Said | undefined } {
  const [want, setWant] = useState(STEP);
  const top = useAsk('get_record', { ref: refToRecord(ref, 'message', root) });
  const { records: latest, more, loading, error } = useRecords(ref, repliesQuery(root, want));
  // While more is on its way, what was there stays.
  const had = useRef(latest);
  if (!loading) had.current = latest;
  const replies = loading ? had.current : latest;
  const from = useMemo(() => (top.data ? readSaid(top.data.record) : undefined), [top.data]);
  const all = useMemo(() => [...(top.data ? [top.data.record] : []), ...replies.toReversed()], [top.data, replies]);
  const said = useMemo(() => all.map(readSaid).filter((one) => one.id === root || shows(one)), [all, root]);
  const ids = useMemo(() => all.map((one) => one.id), [all]);
  const { records: liked } = useRecords(ids.length > 0 ? ref : null, signsOf(ids));
  return {
    said, root: from, loading: top.loading || (loading && replies.length === 0),
    signs: useMemo(() => readSigns(liked), [liked]),
    outs: useOuts(ref, root, all),
    error: from ? undefined : (top.error ?? error),
    older: more && want < 1000 ? () => setWant((now) => now + STEP) : undefined,
  };
}

/** How far somebody has read, as a number that only they see. Undefined while
 * it is not known, and null if they never read here. */
export function useMark(ref: string | null, what: string): number | null | undefined {
  const { data, error } = useAsk('get_record', ref === null ? null : { ref: refToRecord(ref, 'read', what) });
  if (data) return Number(data.record.fields.n ?? 0);
  // Without a connection it is not known, and then the end is a good place.
  return error ? null : undefined;
}

/** The thread with the newest words that somebody has not read, while the driver
 * says that there is one. */
export function useNewThread(ref: string, some: boolean): string | undefined {
  const { me } = useClient();
  const all = useMark(some ? ref : null, 'threads');
  const { records: marks } = useRecords(some ? ref : null, { kind: 'read', limit: 1000 });
  const { records: roots } = useRecords(some && all !== undefined ? ref : null, newThreads(all ?? 0, me));
  return useMemo(() => {
    if (!some) return undefined;
    const read = new Map(marks.map((one) => [one.id, one.fields]));
    const root = roots.find((one) => read.get(one.id)?.follows !== false && Number(one.fields.last_n) > Number(read.get(one.id)?.n ?? 0));
    // One they only follow, or marked as unread.
    return (root ?? marks.find((one) => one.fields.back === true || one.fields.follows === true))?.id;
  }, [some, marks, roots]);
}

/** Where somebody stopped reading when they came: the number to begin at, and
 * the first message that is new to them. */
export function useBegin(ref: string, wanted: { line: number; id: string } | null | undefined): { begin: number | 'end' | null; newFrom: string | undefined } {
  const client = useClient();
  const [begin, setBegin] = useState<{ begin: number | 'end'; newFrom: string | undefined } | null>(null);
  const asked = useRef(false);
  useEffect(() => {
    if (begin || asked.current || wanted === undefined) return;
    asked.current = true;
    const at = (first: Said | undefined) => setBegin({ begin: wanted?.line ?? first?.line ?? 'end', newFrom: first?.id });
    // Whoever is here for the first time begins at the end. Nobody starts with
    // the first of 100,000 messages.
    // How far they read is asked for each time. What is known from the last
    // time here is wrong once they read on another device, or marked something as
    // unread and went away.
    client.ask('get_record', { ref: refToRecord(ref, 'read', 'channel') })
      .then(({ record }) => client.ask('query', { ref, query: firstNew(Number(record.fields.n ?? 0), client.me) }))
      .then(({ items: [first] }) => at(first && readSaid(first)), () => at(undefined));
  }, [begin, wanted, client, ref]);
  return begin ?? { begin: null, newFrom: undefined };
}

/** The message that an address leads to: where it is in the channel, and the
 * thread it is in. Undefined while that is not known, null for none. */
export function useWanted(ref: string, id: string | undefined): { line: number; id: string; thread: string | undefined } | null | undefined {
  const { data, error } = useAsk('get_record', id === undefined ? null : { ref: refToRecord(ref, 'message', id) });
  const said = data && readSaid(data.record);
  const inside = said && said.line === undefined ? said.thread : undefined;
  const root = useAsk('get_record', inside ? { ref: refToRecord(ref, 'message', inside) } : null);
  return useMemo(() => {
    if (id === undefined || error instanceof Problem || root.error instanceof Problem) return null;
    if (said?.line !== undefined) return { line: said.line, id: said.id, thread: undefined };
    if (!inside || !root.data) return undefined;
    return { line: readSaid(root.data.record).line ?? 0, id: inside, thread: inside };
  }, [id, data, error, root.data, root.error]);
}
