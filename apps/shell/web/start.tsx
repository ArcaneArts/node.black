// The one page only an app has: where is your node.black? After that the web app's own pages take
// over, with a sign-in that goes through Rust.

import { type Auth } from '@node-black/app';
import { isOut, signIn } from '@node-black/client';
import { type Host, Ui } from '@node-black/ui';
import { invoke } from '@tauri-apps/api/core';
import { type Answer, type Finds, type Found, type Offer, Where } from '../../desktop/web/first/where.tsx';
import { through, toError } from './wire.ts';

export type { Found };

/** `Place` in `src/line/mod.rs`. */
export interface Place {
  address: string;
  name: string | null;
}

/** Whether somebody is signed in there as well. */
export const placeNow = () => invoke<(Place & { signed_in: boolean }) | null>('place');
export const belong = (to: Place | null) => invoke<void>('belong', { to });

/** What Rust says, with its errors as the page knows them. */
const asks = <T,>(what: string, input?: Record<string, unknown>): Promise<T> => invoke<T>(what, input).catch((e: unknown) => { throw toError(e); });

const finds: Finds = {
  find: (text) => asks<Answer>('find_server', { text }),
  belong: ({ address, name }) => belong({ address, name }),
  nextDoor: () => invoke<Offer | null>('next_door').catch(() => null),
  goOn: async () => {
    const place = await asks<Place>('go_on').catch((e: unknown) => { throw isOut(e) ? new Error('That sign-in is over. Sign in here.') : e; });
    return { ...place, safe: true, invite: null, code: null };
  },
};

/** For pages before the app is open. There are no people yet, and nowhere to go. */
export const nobodyYet = (device: string): Host => ({ go: () => {}, href: (to) => to, me: '', now: Date.now, device, person: (id) => ({ id, name: id, is: 'person' }) });

/** Finds a server and makes this app belong to it. */
export function Address({ app, device, last, onFound }: { app: string; device: string; last: string | undefined; onFound: (found: Found) => void }) {
  return <Ui host={nobodyYet(device)}><Where app={app} device={device} last={last} finds={finds} onFound={onFound} /></Ui>;
}

/** Signing in from an app: the browser's way, through Rust, which keeps the key. A passkey belongs to
 * the address of a server, and an app has none. So for that the app opens the browser of the device,
 * where somebody says yes, and waits for the answer. */
export const shellAuth = (): Auth => ({ ...signIn({ fetch: through }), passkeysWork: () => false, outside: (link) => invoke('outside', { link }) });
