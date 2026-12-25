import { App, madeUpDevice } from '@node-black/app';
import { withChannels } from '@node-black/chat-web/stand-in';
import { memoryKeep, nodeOf, refOf } from '@node-black/client';
import { standIn, THEN, tidewater } from '@node-black/client/stand-in';
import type { Sync } from '@node-black/ui';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { DRIVERS } from './drivers.ts';

// There is no server yet, so this is a made-up organization in memory. The
// address can ask for an awkward case: ?me=dana, ?plug=off, ?slow, ?large.
const asked = new URLSearchParams(location.search);
const me = asked.get('me') ?? 'sam';
const wire = standIn({ me, wait: asked.has('slow') ? 60_000 : 0, world: withChannels(THEN, asked.has('large')) });

const world = tidewater(THEN);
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
