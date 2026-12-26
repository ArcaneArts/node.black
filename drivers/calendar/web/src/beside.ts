// The calendars below Calendar in the sidebar, with the names and colors they have in
// the app.

import { type Entry, useClient } from '@node-black/client';
import { byName, type These } from '@node-black/app';
import { type Shade, type Tint, TINTS } from '@node-black/ui';
import { useMemo, useSyncExternalStore } from 'react';
import { colored, named } from './events.ts';

/** The colors as the app draws them. Only it knows which ones the calendars have that
 * nobody gave a color, and the sidebar does not work that out again. */
let colors: ReadonlyMap<string, Tint | Shade> = new Map();
const tells = new Set<() => void>();
export function sayColors(all: readonly { node: Entry; tint: Tint | Shade }[]): void {
  if (all.length === colors.size && all.every((one) => colors.get(one.node.ref) === one.tint)) return;
  colors = new Map(all.map((one) => [one.node.ref, one.tint]));
  for (const tell of tells) tell();
}
const listen = (tell: () => void) => { tells.add(tell); return () => { tells.delete(tell); }; };

/** The order beside the calendar and in the sidebar: calendars first, by name. */
export const inOrder = <T extends { node: Entry; other: boolean }>(all: readonly T[]): T[] => all.toSorted((a, b) => Number(a.other) - Number(b.other) || byName(a.node, b.node));

/** Not the tables and other things with dates. They are between the events, and have
 * an app of their own. */
export function useCalendars(nodes: readonly Entry[]): readonly These[] {
  const { me } = useClient();
  const known = useSyncExternalStore(listen, () => colors);
  return useMemo(() => {
    const own = colored(nodes, TINTS);
    return named(nodes.filter((one) => one.kind === 'calendar'), me).toSorted(byName).map(({ ref, name, look }) => ({ ref, name, tint: look?.color ?? known.get(ref) ?? own.get(ref) ?? 'blue' }));
  }, [nodes, me, known]);
}
