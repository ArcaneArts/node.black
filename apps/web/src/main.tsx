import { App, madeUpDevice } from '@node-black/app';
import { withChannels } from '@node-black/chat-web/stand-in';
import { memoryKeep, nodeOf, refOf } from '@node-black/client';
import { standIn, THEN, tidewater, type World } from '@node-black/client/stand-in';
import { withMail } from '@node-black/mail-web/stand-in';
import type { Sync } from '@node-black/ui';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { DRIVERS } from './drivers.ts';

// There is no server yet, so this is a made-up organization in memory. The
// address can ask for an awkward case: ?me=dana, ?plug=off, ?slow, ?big for an
// inbox with that many conversations, and ?large for a channel with 100,000
// messages.
const asked = new URLSearchParams(location.search);
const me = asked.get('me') ?? 'sam';
/** What drivers bring to the made-up organization. */
const filled = (world: World): World => withChannels(THEN, asked.has('large'))(withMail(world, { now: THEN, big: Number(asked.get('big') ?? 0) }));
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
