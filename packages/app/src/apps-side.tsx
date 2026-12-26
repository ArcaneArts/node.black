// What stands below an app in the sidebar while somebody is in it: each calendar
// below Calendar. The app says which with `beside`, and nothing here knows any kind.

import { type Entry, nodeOf, refOf, useAsk, useAskAll, useClient, useList } from '@node-black/client';
import type { Place, PlacesInside } from '@node-black/ui';
import { useMemo, useRef } from 'react';
import type { AppScreen, AppWeb, These } from './driver.ts';
import { actsOn, useNodeActs } from './node-acts.tsx';
import { toldApart } from './pins.ts';
import { LATELY } from './places-side.tsx';
import { toApp, useRoute } from './route.ts';
import { useKinds, useSetup } from './setup.tsx';

const NONE: readonly never[] = [];
const CLOSED: PlacesInside = { open: false, places: NONE };
const names = new Intl.Collator('en', { numeric: true, sensitivity: 'base' });
/** The order they stand in below an app, for a list of the same things in the app. */
export const byName = (a: { name: string }, b: { name: string }): number => names.compare(a.name, b.name);

/** `of` is what goes with the place of an app, and `at` the place somebody is at if
 * it is one that has opened. `on` is false where there is no sidebar, and then
 * nothing is asked for. */
export function useAppsBeside(on: boolean): { of: (app: AppWeb) => Partial<Place>; at: string | undefined } {
  const route = useRoute();
  const client = useClient();
  const { only } = useSetup();
  const { apps, leadOf, appOf } = useKinds();
  // An app for one job begins with its job.
  const screen = route.is === 'app' ? { id: route.app, at: route.at } : only !== undefined && route.is === 'tree' && route.path === '/' ? { id: only, at: '' } : undefined;
  const app = on && screen ? apps.find((one) => one.id === screen.id && one.beside) : undefined;
  const here: AppScreen = { at: screen?.at ?? '', open: route.query.get('open') ?? undefined };

  // The app asks the same, so this is no question of its own.
  const { items: found, loading } = useList('find', app ? app.finds : null);
  const { data: lately } = useAsk('suggest', app?.beside?.which === 'lately' ? LATELY : null);
  const isLately = app?.beside?.which === 'lately';
  const order = useRef<{ app: string | undefined; refs: string[] }>({ app: undefined, refs: [] });
  const nodes = useMemo((): readonly Entry[] => {
    const all = found.filter((one) => one.level !== null && one.trashed === null);
    if (!isLately) return all.toSorted(byName);
    // With only one there is nothing to choose, however often somebody was at it.
    if (!app || all.length < 2 || !lately) return NONE;
    const latest = lately.filter((one) => appOf(one.kind)?.id === app.id).map((one) => one.ref);
    // They keep their places while somebody goes from one to the next, or the next
    // press would land on another one.
    const was = order.current.app === app.id ? order.current.refs.filter((ref) => (latest as string[]).includes(ref)) : [];
    const refs = [...latest.filter((ref) => !was.includes(ref)), ...was];
    order.current = { app: app.id, refs };
    return refs.flatMap((ref) => all.find((one) => one.ref === ref) ?? client.entry(ref) ?? []);
  }, [found, lately, isLately, app, appOf, client]);
  if (!app) order.current = { app: undefined, refs: [] };

  // The drivers stay the same for as long as the app runs, and so do these hooks.
  const drawn = new Map(apps.flatMap((one) => (one.beside?.useThese ? [[one.id, one.beside.useThese(one.id === app?.id ? nodes : NONE)] as const] : [])));
  const named = useMemo(() => { const called = toldApart(nodes); return nodes.map((one): These => ({ ...leadOf(one), ref: one.ref, name: called.get(one.ref) ?? one.name })); }, [nodes, leadOf]);
  const these = app ? (drawn.get(app.id) ?? named) : NONE;
  const count = app?.count;
  const statuses = useAskAll('get_status', count ? these.map(({ ref }) => ({ ref })) : []);

  const all = useNodeActs();
  const acts = useMemo(() => actsOn(all, (one: Place) => nodes.find((node) => node.ref === one.id) as Entry), [all, nodes]);
  /** Whether one that was opened before had something to choose. */
  const chooses = useRef(new Map<string, boolean>());
  // Where there were several lately, or one of many, it leads there.
  const opens = these.length >= (isLately ? 1 : 2);
  if (app && !loading) chooses.current.set(app.id, opens);
  if (!app || !opens) return { at: undefined, of: (one) => (on && one.beside && (one.id === app?.id ? loading : chooses.current.get(one.id) !== false) ? { inside: CLOSED } : {}) };

  const [beside, stays] = [app.beside, app.beside?.stays?.(here.at) ?? ''];
  const chosen = beside?.at ? beside.at(here) : here.open && refOf(nodeOf(here.open));
  const at = these.some((one) => one.ref === chosen) ? chosen : undefined;
  const places = these.map(({ ref, ...one }, i): Place => {
    const [node, status] = [nodes.find((each) => each.ref === ref), statuses[i]?.data];
    return { ...one, id: ref, to: `${toApp(app.id, stays)}?open=${encodeURIComponent(ref)}`, ...(count && node && status && count([{ node, status }])) };
  });
  return {
    of: (one) => (one.id === app.id ? { inside: { open: true, places, at, acts }, ...(at !== undefined && { to: toApp(app.id, stays) }) } : one.beside && chooses.current.get(one.id) !== false ? { inside: CLOSED } : {}),
    at: at === undefined ? `app-${app.id}` : undefined,
  };
}
