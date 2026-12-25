// How screens look at things and change them.

import { createContext, type ReactNode, useCallback, useContext, useEffect, useMemo, useRef, useSyncExternalStore } from 'react';
import { type Client, type Doing, type DoOptions, type Moving, newId, type State } from './client.ts';
import type { Answer, Entry, Event, Input, NodeRecord, OpId, Present, Query } from './generated.ts';

const Context = createContext<Client | null>(null);

export function ClientProvider({ client, children }: { client: Client; children: ReactNode }) {
  useEffect(() => client.start(), [client]);
  return <Context value={client}>{children}</Context>;
}

export function useClient(): Client {
  const client = useContext(Context);
  if (!client) throw new Error('Put <ClientProvider client={…}> around the app');
  return client;
}

const NOTHING: State<never> = { data: undefined, error: undefined, loading: false, old: false };

/** Any answer, kept up to date while it is on screen. Null asks nothing, for
 * when it depends on something that is not known yet. */
export function useAsk<O extends OpId>(op: O, input: Input<O> | null): State<Answer<O>> {
  const client = useClient();
  // The input is usually written on the spot, so it is compared by what it says.
  const key = input === null ? null : JSON.stringify(input);
  const same = useMemo(() => input, [key]);
  const subscribe = useCallback((tell: () => void) => (same === null ? () => {} : client.subscribe(op, same, tell)), [client, op, same]);
  return useSyncExternalStore(subscribe, () => (same === null ? NOTHING : client.state(op, same)));
}

/** The same question about several things, such as the events of every calendar.
 * The answers come in the order of the inputs. */
export function useAskAll<O extends OpId>(op: O, inputs: readonly Input<O>[]): readonly State<Answer<O>>[] {
  const client = useClient();
  const key = JSON.stringify(inputs);
  const same = useMemo(() => inputs, [key]);
  const last = useRef<readonly State<Answer<O>>[]>([]);
  const subscribe = useCallback((tell: () => void) => {
    const stops = same.map((one) => client.subscribe(op, one, tell));
    return () => {
      for (const stop of stops) stop();
    };
  }, [client, op, same]);
  return useSyncExternalStore(subscribe, () => {
    const now = same.map((one) => client.state(op, one));
    // The same list as long as nothing in it changed.
    if (now.length !== last.current.length || now.some((one, i) => one !== last.current[i])) last.current = now;
    return last.current;
  });
}

type Item<O extends OpId> = Answer<O> extends { items: (infer T)[]; next: string | null } ? T : never;
/** The operations that answer with a long list, in parts. */
type Listed = { [O in OpId]: Item<O> extends never ? never : O }[OpId];

export interface Listing<T> extends Omit<State<unknown>, 'data'> {
  items: readonly T[];
  /** There is more. `Browse` calls `bringMore` near the end. */
  more: boolean;
  bringMore: () => void;
}

const NONE: readonly never[] = [];

/** A long list, which brings more when the end comes near. */
export function useList<O extends Listed>(op: O, input: Input<O> | null): Listing<Item<O>> {
  const client = useClient();
  const { data, error, loading, old } = useAsk(op, input);
  const page = data as { items: Item<O>[]; next: string | null } | undefined;
  const now = useRef(input);
  now.current = input;
  const bringMore = useCallback(() => {
    if (now.current !== null) client.more(op, now.current);
  }, [client, op]);
  return { items: page?.items ?? NONE, more: page?.next != null, bringMore, error, loading, old };
}

/** One node, by ref or path. */
export const useNode = (target: string | null): State<Entry> => useAsk('get', target === null ? null : { ref: target });
/** What is in a node. */
export const useInside = (target: string | null): Listing<Entry> => useList('list', target === null ? null : { ref: target });

/** Records in a node, such as the events in a calendar. */
export function useRecords(ref: string | null, query: Query): { records: readonly NodeRecord[]; more: boolean } & Omit<State<unknown>, 'data'> {
  const { data, ...rest } = useAsk('query', ref === null ? null : { ref, query });
  return { records: data?.items ?? NONE, more: data?.more ?? false, ...rest };
}

/** Does something:
 * `const it = act('trash', { ref }); say('…is in the trash', it.undo);`
 * It shows at once. If it is refused it is taken back, and the app says why. */
export function useDo(): <O extends OpId>(op: O, input: Input<O>, options?: DoOptions<O>) => Doing<O> {
  const client = useClient();
  return useCallback((op, input, options) => client.do(op, input, options), [client]);
}

export interface Choice<T> {
  /** What was chosen, or what `read` makes of nothing. */
  value: T;
  /** Whether that is known. Only at the very first start on a device it takes a
   * moment. */
  known: boolean;
  /** Chooses, on all of their devices. Null takes the choice back. Returns what
   * undoes it. It waits if there is no connection. */
  choose: (value: T | null) => () => void;
}

/** One thing somebody chose for themselves, such as how they like to open a
 * format: `useChoice('open/json', (value) => (value === 'code' ? 'code' : 'form'))`.
 * It goes with the account, and nobody else sees it. `read` gets `undefined`
 * if nothing was chosen, and has to make sense of anything, because an older app
 * or a script may have written it. */
export function useChoice<T>(name: string, read: (value: unknown) => T): Choice<T> {
  const client = useClient();
  const { data, loading } = useAsk('get_choices', {});
  const kept: unknown = data?.values[name];
  // A new answer that says the same is no news for a screen.
  const key = JSON.stringify(kept);
  const reads = useRef(read);
  reads.current = read;
  const value = useMemo(() => reads.current(kept), [key]);
  const choose = useCallback((next: T | null) => {
    const before = client.state('get_choices', {}).data?.values[name] ?? null;
    client.do('set_choices', { values: { [name]: next } });
    return () => void client.do('set_choices', { values: { [name]: before } });
  }, [client, name]);
  return useMemo(() => ({ value, known: !loading, choose }), [value, loading, choose]);
}

export interface Going {
  online: boolean;
  /** When the server last said anything. */
  since: number;
  /** Changes that did not arrive yet, oldest first. */
  moving: readonly Moving[];
}

/** Whether there is a connection, and what is on its way. */
export function useGoing(): Going {
  const client = useClient();
  const moving = useSyncExternalStore(client.onStatus, client.onTheWay);
  const online = useSyncExternalStore(client.wire.online.subscribe, client.wire.online.get);
  return useMemo(() => ({ online, since: client.lastSeen(), moving }), [client, online, moving]);
}

/** One name for each window, because the same person can have several. */
const SCREEN = newId();

/** Who is looking at a node right now, and says that you are. `place` is where
 * in it you are, such as a place in a text. */
export function useHere(ref: string | null, place: unknown = null): readonly Present[] {
  const client = useClient();
  const { data } = useAsk('here', ref === null ? null : { ref });
  const where = JSON.stringify(place);
  const now = useRef(where);
  const said = useRef('');
  const again = useRef(() => {});
  useEffect(() => {
    if (ref === null) return;
    const stop = client.listen(ref);
    const arrive = () => {
      said.current = now.current;
      void client.wire.run('arrive', { ref, screen: SCREEN, place: JSON.parse(now.current) as unknown }).catch(() => {});
    };
    again.current = arrive;
    arrive();
    const timer = setInterval(() => document.visibilityState === 'visible' && arrive(), 45_000);
    return () => {
      clearInterval(timer);
      stop();
      again.current = () => {};
      void client.wire.run('leave', { ref, screen: SCREEN }).catch(() => {});
    };
  }, [client, ref]);
  // Somewhere else on the same page. Nobody leaves for that: both would be on
  // their way at once, and if leaving came in last, the others would not see them.
  useEffect(() => {
    now.current = where;
    if (said.current !== where) again.current();
  }, [where]);
  return useMemo(() => (data ?? []).filter((one) => one.screen !== SCREEN), [data]);
}

/** Messages that are not kept, such as that somebody is typing. Returns what
 * sends one. */
export function useSignals(ref: string | null, hear: (event: Extract<Event, { type: 'live' }>) => void): (message: string, values?: Record<string, unknown>) => void {
  const client = useClient();
  const now = useRef(hear);
  now.current = hear;
  useEffect(() => (ref === null ? undefined : client.listen(ref, (event) => now.current(event))), [client, ref]);
  return useCallback((message, values = {}) => {
    if (ref !== null) void client.wire.run('signal', { ref, message, values }).catch(() => {});
  }, [client, ref]);
}
