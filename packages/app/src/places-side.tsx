// What stands under the apps in the sidebar: what somebody pinned, in their order,
// and where they were lately. Both go with the account.

import { type Entry, nodeOf, refOf, TOP, Unreachable, useAsk, useAskAll, useClient } from '@node-black/client';
import { type Acts, acts, type Place, type PlaceGroup, say } from '@node-black/ui';
import { ArrowDown, ArrowUp, Pin, PinOff } from 'lucide-react';
import { useEffect, useMemo, useState, useSyncExternalStore } from 'react';
import { useLines } from './find/lines.ts';
import type { KindWeb } from './driver.ts';
import { movedTo, type Pinned, pinnedIn, pinOf, placesOf, toldApart } from './pins.ts';
import { useAddress, useKinds, useMe, useSetup } from './setup.tsx';

export interface Pins {
  all: readonly Pinned[];
  has: (ref: string) => boolean;
  pin: (node: Pick<Entry, 'ref' | 'name'>) => void;
  unpin: (node: Pick<Entry, 'ref' | 'name'>) => void;
  /** `to` counts among those that are shown. */
  move: (ref: string, to: number, shown: readonly string[]) => void;
}

export function usePins(): Pins {
  const client = useClient();
  const { data } = useAsk('get_choices', {});
  return useMemo(() => {
    const all = pinnedIn(data?.values ?? {});
    const set = (values: Record<string, number | null>) => void client.do('set_choices', { values });
    const at = (ref: string) => all.find((one) => one.ref === refOf(nodeOf(ref)));
    return {
      all,
      has: (ref) => at(ref) !== undefined,
      pin: ({ ref, name }) => {
        set({ [pinOf(ref)]: (all.at(-1)?.at ?? 0) + 1 });
        say(`${name} is pinned`, () => set({ [pinOf(ref)]: null }));
      },
      unpin: ({ ref, name }) => {
        const was = at(ref)?.at ?? null;
        set({ [pinOf(ref)]: null });
        say(`${name} is not pinned any more`, () => set({ [pinOf(ref)]: was }));
      },
      // One that cannot be opened now keeps its place among the others.
      move: (ref, to, shown) => {
        const rest = shown.filter((one) => one !== ref);
        const next = rest[to];
        const others = all.filter((one) => one.ref !== ref);
        const place = next === undefined ? (rest.length === 0 ? to : others.findIndex((one) => one.ref === rest.at(-1)) + 1) : others.findIndex((one) => one.ref === next);
        set(movedTo(all, ref, place));
      },
    };
  }, [client, data]);
}

/** Where somebody is right now, for the one place that is marked. */
let here: string | null = null;
const tells = new Set<() => void>();
const be = (ref: string | null) => { here = ref; for (const tell of tells) tell(); };
const listen = (tell: () => void) => { tells.add(tell); return () => tells.delete(tell); };
/** How long somebody stays before it counts as having been there. */
const STAYS = 600;

/** Counts as being at a node, for Recent and for what is suggested. `NodeScreen`
 * does this by itself. An app that shows a node in another way says so with this.
 * What is in it does not count, only the node: a calendar, and no event. */
export function useBeingAt(ref: string | null): void {
  const client = useClient();
  const node = ref === null ? null : refOf(nodeOf(ref));
  useEffect(() => {
    if (node === null || client.me === '') return;
    be(node);
    const timer = setTimeout(() => { client.wire.run('visit', { ref: node }).then(() => client.renew('suggest'), () => {}); }, STAYS);
    return () => {
      clearTimeout(timer);
      if (here === node) be(null);
    };
  }, [client, node]);
}

type Called = ReturnType<NonNullable<KindWeb['useNames']>>;
const nobody: Called = new Map();
/** What the drivers call some of these, where that is not their name. */
function useCalled(all: readonly { ref: string; kind: string }[]): Called {
  const { drivers } = useSetup();
  // The drivers stay the same for as long as the app runs, and so do these hooks.
  const found = drivers.flatMap((one) => Object.entries(one.kinds)).flatMap(([id, { useNames }]) => (useNames ? [useNames(all.filter(({ kind }) => kind === id).map(({ ref }) => ref))] : []));
  return found.length > 1 ? new Map(found.flatMap((one) => [...one])) : (found[0] ?? nobody);
}

/** How many stand there at first, and after "Show more". */
const [FEW, MANY] = [5, 20];
/** Where they were lately. The sidebar asks this once for all of it. */
export const LATELY = { text: '', what: 'nodes', limit: 50 } as const;

/** Pinned and Recent. `on` is false where there is no sidebar, and then nothing is
 * asked for. */
export function usePlacesBeside(on: boolean): { groups: PlaceGroup[]; at: string | undefined } {
  const client = useClient();
  const pins = usePins();
  const me = useMe();
  const address = useAddress();
  const { leadOf } = useKinds();
  const { suggested } = useLines();
  const [more, setMore] = useState(false);
  const now = useSyncExternalStore(listen, () => here);
  const entries = useAskAll('get', on ? pins.all.map(({ ref }) => ({ ref })) : []);
  const { data: lately } = useAsk('suggest', on ? LATELY : null);
  // What they cannot open any more is not there, also not as a gap. Without a
  // connection, something can be pinned that was only ever seen in a list.
  const pinned = useMemo(() => entries.flatMap(({ data, error }, i) => {
    const one = data ?? (error instanceof Unreachable ? client.entry(pins.all[i]?.ref ?? '') : undefined);
    return one && one.level !== null && one.trashed === null ? [one] : [];
  }), [entries, client, pins]);
  const recent = useMemo(() => placesOf(lately ?? [], (one) => pins.has(one.ref) || one.ref === TOP || one.ref === me?.users || one.kind === 'user').slice(0, MANY), [lately, pins, me?.users]);
  const called = useCalled([...pinned, ...recent]);
  const known = <T extends { ref: string }>(all: readonly T[]) => all.filter(({ ref }) => called.get(ref) !== null);
  const last = known(recent).slice(0, more ? MANY : FEW);
  const names = toldApart([...known(pinned), ...last].map((one) => (called.has(one.ref) ? { ...one, name: called.get(one.ref)?.name ?? '', above: [] } : one)));
  /** What a place looks like, and what it is called here. */
  const as = (ref: string) => ({ ...called.get(ref), name: names.get(ref) ?? '' });

  const shown = pinned.map((one) => one.ref);
  const at = (one: Place) => shown.indexOf(one.id.replace(/^pin-/, '') as Entry['ref']);
  const move = (one: Place, by: number) => pins.move(shown[at(one)] ?? '', at(one) + by, shown);
  const doing = acts<Place>()('place', {
    up: { label: 'Move up', icon: ArrowUp, keys: 'Alt+ArrowUp', fits: (on) => at(on) > 0, does: (on) => move(on, -1) },
    down: { label: 'Move down', icon: ArrowDown, keys: 'Alt+ArrowDown', fits: (on) => at(on) < shown.length - 1, does: (on) => move(on, 1) },
    unpin: { label: 'Unpin', icon: PinOff, does: (on) => pins.unpin({ ref: shown[at(on)] ?? 'node:', name: on.name }) },
    pin: { label: 'Pin', icon: Pin, does: (on) => pins.pin({ ref: on.id.replace(/^lately-/, '') as Entry['ref'], name: on.name }) },
  });
  const [own, other]: [Acts<Place>, Acts<Place>] = [[doing.up, doing.down, '-', doing.unpin], [doing.pin]];
  return {
    groups: [
      { name: 'Pinned', acts: own, onMove: (id, to) => pins.move(id.replace(/^pin-/, ''), to, shown), places: known(pinned).map((one): Place => ({ ...leadOf(one), ...as(one.ref), id: `pin-${one.ref}`, to: address(one) })) },
      {
        name: 'Recent', acts: other,
        places: last.map((one): Place => {
          const { id, to, note: _, marks: __, ...lead } = suggested(one);
          return { ...lead, ...as(one.ref), id: `lately-${id}`, to };
        }),
        ...(recent.length > FEW && { more: { less: more, does: () => setMore(!more) } }),
      },
    ],
    at: now !== null && shown.includes(now as Entry['ref']) ? `pin-${now}` : undefined,
  };
}
