// An app that is open: the locked frame, and the line to it.

import { useDevice } from '@node-black/app';
import { type Entry, useClient, type User } from '@node-black/client';
import { Canvas, say } from '@node-black/ui';
import { useEffect, useRef } from 'react';
import type { ToFrame } from '../frame/frame.tsx';
import type { Place } from '../kit/plan.ts';
import type { App } from '../kit/read.ts';
import { Broker } from './broker.ts';
import './running.css';

/** Where the frame is. In an app for a phone or a computer it comes from the
 * same place as pictures, because pages of the app itself get another policy. */
function addressOf(contents: string): string {
  const own = /^nbk:|^https?:\/\/nbk\.localhost/.test(contents);
  return own ? new URL('/frames/applet.html', contents).href : '/frames/applet.html';
}

export function Running({ node, app, places, me, users }: { node: Entry; app: App; places: ReadonlyMap<string, Place>; me: string; users: readonly User[] }) {
  const client = useClient();
  const { name: device } = useDevice();
  const frame = useRef<HTMLIFrameElement>(null);
  const now = useRef({ places, users, node });
  now.current = { places, users, node };
  const address = addressOf(client.wire.address({ ref: node.ref }));

  useEffect(() => {
    const box = frame.current;
    if (!box) return undefined;
    const { port1: line, port2: theirs } = new MessageChannel();
    let given = false;
    const theme = (): ToFrame & { t: 'theme' } => ({ t: 'theme', theme: matchMedia('(prefers-color-scheme: dark)').matches && document.documentElement.dataset['theme'] !== 'light' || document.documentElement.dataset['theme'] === 'dark' ? 'dark' : 'light' });
    const broker = new Broker({
      client, places: now.current.places,
      // Whoever pressed something in the frame has just used it, and the frame has
      // the focus. Right after a press on this page, such as "Allow this", that is no
      // proof, so the frame has to say so as well.
      pressed: () => navigator.userActivation?.isActive === true && document.activeElement === box,
      tell: (id, answer) => line.postMessage({ t: 'answer', id, answer } satisfies ToFrame),
      onChanged: (place, undo) => say(`${now.current.node.name.replace(/\.applet$/i, '')} changed something in ${client.entry(place.ref)?.name ?? 'a place'}`, undo),
    });
    line.onmessage = ({ data }) => broker.hear(data);
    // Only our own frame says this, and it gets the line once. Whatever is in it
    // after that has nobody to talk to.
    const hear = (e: MessageEvent) => {
      if (given || e.source !== box.contentWindow || e.data?.t !== 'here') return;
      given = true;
      const { users } = now.current;
      const open: ToFrame = { t: 'open', code: app.code, people: users.map(({ id, name }) => ({ id, name })), avatars: users.filter((one) => one.avatar).map((one) => one.id), me, theme: theme().theme, device };
      // Its origin is none, so there is no name to send it to.
      box.contentWindow?.postMessage(open, '*', [theirs]);
    };
    addEventListener('message', hear);
    const dark = matchMedia('(prefers-color-scheme: dark)');
    const turned = () => line.postMessage(theme());
    dark.addEventListener('change', turned);
    box.src = address;
    return () => {
      removeEventListener('message', hear);
      dark.removeEventListener('change', turned);
      broker.close();
      line.close();
    };
  }, [client, app, address, me, device]);

  return (
    <Canvas reason="An app that somebody wrote, locked in" label={node.name} tall>
      {/* With forms, or the browser does not tell our own code that one was sent. The policy keeps them from going anywhere. */}
      <iframe key={app.code} ref={frame} title={node.name} sandbox="allow-scripts allow-forms" allow="" referrerPolicy="no-referrer" className="applet-frame" />
    </Canvas>
  );
}
