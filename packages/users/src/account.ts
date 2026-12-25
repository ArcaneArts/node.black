// Everything the page of an account reads, in one place.

import { useMe } from '@node-black/app';
import { type Connection, type Entry, nodeOf, type Opened, refOf, useAsk, useAskAll, useGoing, useList, useNode } from '@node-black/client';
import { useWords } from '@node-black/ui';
import { useMemo } from 'react';
import type { Lit } from './map.tsx';
import { called, flat, type Has, hasIn, mapOf, openedBy, type Spot, throughLimits } from './reach.ts';

const DAY = 86_400_000;
const NOTHING: Has = { level: null, given: undefined, through: [], asked: 0 };
const NONE: readonly Connection[] = [];

export function useAccount(node: Entry) {
  const who = nodeOf(node.ref);
  const me = useMe();
  const { midnight } = useWords();
  const { online, since } = useGoing();
  const { data: manifests } = useAsk('kinds', {});
  const now = since || Date.now();
  const today = midnight(now);
  const { items: users } = useList('avatars', {});
  const user = users.find((one) => one.id === who);
  const { data: usersFolder } = useNode(me ? me.users : null);
  const self = me?.user.id === who;
  const avatar = user?.avatar ?? false;
  const manages = usersFolder?.level === 'admin' && !self;
  const keeps = self || (avatar && node.level === 'admin');

  // The map: every kind that is a place, and not a file.
  const places = useMemo(() => ['folder', ...(manifests ?? []).flatMap((one) => one.kinds).filter((one) => one.id !== 'file' && one.id !== 'folder' && one.id !== 'user' && (one.extensions.length === 0 || one.records.length > 0)).map((one) => one.id)], [manifests]);
  const found = useAskAll('find', me ? places.map((kind) => ({ kind, limit: 400 })) : []);
  const { items: atTop } = useList('list', me?.level ? { ref: me.top.ref } : null);
  const map = useMemo((): Spot | null => {
    if (!me || !user || found.some((one) => one.loading)) return null;
    const folders = [...found.flatMap((one) => one.data?.items ?? []), ...atTop.filter((one) => one.level === null)];
    return mapOf({ top: { id: nodeOf(me.top.ref), name: me.level ? me.top.name : 'Everything you share' }, folders, own: { id: who, name: self ? 'Your own folder' : `${user.name}'s own folder`, open: node.level !== null }, users: nodeOf(me.users) });
  }, [me, user, found, atTop, self, who, node.level]);
  const spots = useMemo(() => (map ? flat(map).filter((one) => !one.shut) : []), [map]);
  const asked = me?.level ? spots : spots.slice(1);
  const lists = useAskAll('get_access', asked.map((one) => ({ ref: refOf(one.id) })));
  const has = useMemo(() => new Map(asked.map((one, i) => [one.id, hasIn(lists[i]?.data, who)])), [asked, lists, who]);
  const own = (id: string): Has => has.get(id) ?? (id === who ? { ...NOTHING, level: 'admin' } : NOTHING);
  const entries = useMemo(() => new Map(found.flatMap((one) => one.data?.items ?? []).map((one) => [nodeOf(one.ref), one])), [found]);
  /** The same map, with a lock on each folder that keeps this account out. */
  const locked = useMemo((): Spot | null => {
    const lock = (at: Spot): Spot => ({ ...at, ...(own(at.id).level === null && at.id !== who && (at.shut || entries.get(at.id)?.limited) && { closed: true as const }), children: at.children.map(lock).toSorted((a, b) => Number(a.closed ?? false) - Number(b.closed ?? false)) });
    return map && lock(map);
  }, [map, has, entries]);

  const ways = useAsk('connections', user && (keeps || manages) ? { user: who } : null).data ?? NONE;
  const ais = useMemo(() => ways.filter((one) => one.kind === 'ai' || one.kind === 'key'), [ways]);
  const devices = useMemo(() => ways.filter((one) => one.kind === 'device' || (one.kind === 'browser' && one.on)).toSorted((a, b) => (b.used ?? b.made) - (a.used ?? a.made)), [ways]);

  const month = today - 30 * DAY;
  const looks = user && (keeps || manages) ? (avatar ? [undefined] : ais.map((one) => one.id)) : [];
  const opened = useAskAll('opened_by', looks.map((through) => ({ user: who, ...(through && { through }), since: month, limit: 1000 })));
  const openedOf = useMemo(() => new Map(looks.map((through, i) => {
    const items: readonly Opened[] = opened[i]?.data?.items ?? [];
    return [through ?? 'self', { items, more: opened[i]?.data?.next != null, by: map && openedBy(items, map), times: items.reduce((sum, one) => sum + one.times, 0) }] as const;
  })), [opened, map, looks.join()]);

  const look = (one: Connection | undefined) => (id: string): Lit => {
    const mine = own(id);
    const times = openedOf.get(one?.id ?? 'self')?.by?.get(id) ?? 0;
    if (user?.state === 'off' || (one && !one.on)) return { level: null };
    if (one) return { level: map ? throughLimits(mine.level, one.limits, map, id) : null, opened: times, given: one.limits.only?.includes(id) ? { level: one.limits.level, until: one.until } : undefined };
    const warn = mine.asked > 0 ? `Asked for ${mine.asked === 1 ? 'once' : `${mine.asked} times`}` : mine.through.length > 0 ? `${mine.through.map((each) => (each === me?.user.id ? 'You' : (users.find((other) => other.id === each)?.name ?? 'Somebody'))).join(' and ')} can get in` : undefined;
    return { level: mine.level, opened: times, given: id === who ? undefined : mine.given, warn };
  };

  /** What a set of folders is called, in a sentence. */
  const said = (only: readonly string[] | null): string => {
    if (!map || only === null) return self ? 'everything you can' : `everything ${user?.name ?? 'they'} can`;
    const names = only.map((id) => (flat(map).some((one) => one.id === id) ? called(map, id, who) : 'a folder you cannot see'));
    return names.length === 0 ? 'nothing' : names.length <= 3 ? new Intl.ListFormat('en').format(names) : `${names.length} folders`;
  };
  return { who, user, users, me, self, avatar, manages, keeps, online, now, today, map: locked, entries, own, ais, devices, openedOf, look, said, usersFolder };
}
export type AccountPage = ReturnType<typeof useAccount>;
