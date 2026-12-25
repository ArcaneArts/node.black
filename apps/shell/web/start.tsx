// The one page only an app has: where is your node.black? After that the web app's own pages take
// over, with a sign-in that goes through Rust.

import { type Auth } from '@node-black/app';
import { signIn } from '@node-black/client';
import { type Host, Ui } from '@node-black/ui';
import { invoke } from '@tauri-apps/api/core';
import { type Answer, type Finds, type Found, Where } from '../../desktop/web/first/where.tsx';
import { through } from './wire.ts';

/** `Place` in `src/line/mod.rs`. */
export interface Place {
  address: string;
  name: string | null;
}

/** Whether somebody is signed in there as well. */
export const placeNow = () => invoke<(Place & { signed_in: boolean }) | null>('place');
export const belong = (to: Place | null) => invoke<void>('belong', { to });

const finds: Finds = {
  find: (text) => invoke<Answer>('find_server', { text }),
  belong: ({ address, name }) => belong({ address, name }),
};

/** For pages before the app is open. There are no people yet, and nowhere to go. */
export const nobodyYet = (device: string): Host => ({ go: () => {}, href: (to) => to, me: '', now: Date.now, device, person: (id) => ({ id, name: id, is: 'person' }) });

/** Finds a server and makes this app belong to it. */
export function Address({ app, device, last, onFound }: { app: string; device: string; last: string | undefined; onFound: (found: Found) => void }) {
  return <Ui host={nobodyYet(device)}><Where app={app} device={device} last={last} finds={finds} onFound={onFound} /></Ui>;
}

/** Signing in from an app: the browser's way, through Rust, which keeps the key. A passkey belongs to
 * the address of a server, and an app has none. */
export const shellAuth = (): Auth => ({ ...signIn({ fetch: through }), passkeysWork: () => false });
