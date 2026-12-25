import { App, madeUpDevice } from '@node-black/app';
import { memoryKeep, nodeOf, refOf } from '@node-black/client';
import { standIn, THEN, tidewater, type World } from '@node-black/client/stand-in';
import { withCalendars } from '@node-black/calendar-web/stand-in';
import { withMail } from '@node-black/mail-web/stand-in';
import type { Sync } from '@node-black/ui';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { DRIVERS } from './drivers.ts';

// There is no server yet, so this is a made-up organization in memory. The
// address can ask for an awkward case: ?me=dana, ?plug=off, ?slow, and ?big for
// an inbox with that many conversations, and ?events for that many in a
// year, or ?events=none for nobody with a calendar.
const asked = new URLSearchParams(location.search);
const me = asked.get('me') ?? 'sam';
/** What drivers bring to the made-up organization. */
const filled = (world: World): World => {
  const events = asked.get('events');
  const all = withCalendars(withMail(world, { now: THEN, big: Number(asked.get('big') ?? 0) }), { now: THEN, many: Number(events) || 0 });
  return events === 'none' ? { ...all, nodes: all.nodes.filter((one) => one.kind !== 'calendar') } : all;
};
const wire = standIn({ me, wait: asked.has('slow') ? 60_000 : 0, world: filled });

const world = filled(tidewater(THEN));
const HERE: Record<string, Sync> = {};
for (const one of world.nodes) HERE[refOf(one.id)] = one.parent === null || ['users', 'projects', 'boathouse', 'budget', 'survey', 'letters', 'attic', 'photos', 'summer', 'summer-0', 'summer-1', 'summer-2', 'support', 'handbook', 'crest', 'contracts', 'lease'].includes(one.id) ? 'here' : 'online';
const inside = (ref: string) => world.nodes.filter((one) => one.parent === nodeOf(ref)).map((one) => refOf(one.id));
const device = madeUpDevice(HERE, inside, innerWidth < 700 ? 'this phone' : 'this Mac');
for (const one of ['api', 'sam']) device.keep?.(refOf(one), 'always');
device.keep?.(refOf('interviews'), 'online');
device.keep?.(refOf('contracts'), 'here');
device.keep?.(refOf('insurance'), 'online');


const root = document.getElementById('root');
if (root) {
  createRoot(root).render(
    <StrictMode>
      <App wire={wire} me={me} drivers={DRIVERS} device={device} keep={memoryKeep()} now={() => THEN} timeZone="UTC" hour12={false} />
    </StrictMode>,
  );
}
if (asked.get('plug') === 'off') setTimeout(() => wire.plug(false), 400);
Object.assign(window, { wire });

if (import.meta.env.PROD && 'serviceWorker' in navigator) navigator.serviceWorker.register('/sw.js').catch(() => {});
