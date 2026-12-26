// The one page only an app has: where is your node.black? After that the web app's own pages take
// over, with a sign-in that goes through Rust.

import { type Auth } from '@node-black/app';
import { signIn } from '@node-black/client';
import { Act, Form, Front, Strip, Text, Ui } from '@node-black/ui';
import { invoke } from '@tauri-apps/api/core';
import { LogIn } from 'lucide-react';
import { useEffect, useState } from 'react';
import { through, toError } from './wire.ts';

/** `Place` in `src/line/mod.rs`. */
export interface Place {
  address: string;
  name: string | null;
}
/** `Found`, there as well. */
export interface Found extends Place {
  safe: boolean;
  invite: string | null;
  /** From a link that signs somebody in, as a demo prints them. */
  code: string | null;
}

/** Whether somebody is signed in there as well. */
export const placeNow = () => invoke<(Place & { signed_in: boolean }) | null>('place');
export const belong = (to: Place | null) => invoke<void>('belong', { to });

/** `Offer` in `src/line/together.rs`: who is signed in in another of our apps. */
interface Offer extends Place {
  who: string;
}

/** Finds a server and makes this app belong to it. */
export function Where({ app, last, onFound }: { app: string; last: string | undefined; onFound: (found: Found) => void }) {
  const [open, setOpen] = useState<Found | null>(null);
  const [offer, setOffer] = useState<Offer | null>(null);
  const [wrong, setWrong] = useState<string>();
  const [busy, setBusy] = useState(false);
  useEffect(() => void invoke<Offer | null>('next_door').then(setOffer, () => {}), []);
  const goOn = async () => {
    setBusy(true);
    try {
      onFound({ ...(await invoke<Place>('go_on')), safe: true, invite: null, code: null });
    } catch (e) {
      setWrong(e instanceof Object && 'said' in e && (e.said as { error?: string }).error === 'signed_out' ? 'That sign-in is over. Sign in here.' : toError(e).message);
      setOffer(await invoke<Offer | null>('next_door').catch(() => null));
      setBusy(false);
    }
  };
  const take = async (found: Found) => {
    await belong({ address: found.address, name: found.name });
    onFound(found);
  };
  return (
    <Ui host={{ go: () => {}, href: (to) => to, me: '', now: Date.now, device: 'this device', person: (id) => ({ id, name: id, is: 'person' }) }}>
      <Front title={app} note="Where is your node.black?">
        {offer && (
          <>
            <Text>{offer.who || 'Somebody'} is signed in at {offer.name ?? new URL(offer.address).host} in another app.</Text>
            <Act main busy={busy} do={{ label: `Go on as ${offer.who || 'the same person'}`, icon: LogIn, does: () => void goOn() }} />
          </>
        )}
        {wrong && <Strip>{wrong}</Strip>}
        <Form
          fields={[{ id: 'address', name: 'Address or invitation', holds: 'text', required: true, example: 'files.example.org' }]}
          {...(last && { start: { address: last } })}
          does={open ? 'Go on without protection' : 'Continue'}
          onChange={() => setOpen(null)}
          onSave={async ({ address }) => {
            try {
              const found = open ?? (await invoke<Found>('find_server', { text: String(address) }));
              if (!found.safe && !open) return setOpen(found);
              await take(found);
            } catch (e) {
              return { address: toError(e).message };
            }
            return undefined;
          }}
        >
          {open && <Strip>What this app and {new URL(open.address).host} say to each other is not protected. Anybody on the same network can read it, and take over your sign-in. Fine at home, and nowhere else.</Strip>}
        </Form>
        <Text quiet small>Whoever runs it knows the address. An invitation is a link, and has it in it.</Text>
      </Front>
    </Ui>
  );
}

/** Signing in from an app: the browser's way, through Rust, which keeps the key. A passkey belongs to
 * the address of a server, and an app has none. So for that the app opens the browser of the device,
 * where somebody says yes, and waits for the answer. */
export const shellAuth = (): Auth => ({ ...signIn({ fetch: through }), passkeysWork: () => false, outside: (link) => invoke('outside', { link }) });
