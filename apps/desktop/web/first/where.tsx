// The first page of every app: where is your node.black? It finds the server for an address or an
// invitation, and says in plain words what is wrong if that does not work.

import { Act, Form, Front, Strip, Text } from '@node-black/ui';
import { LogIn } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';

/** A server this app can belong to. */
export interface Found {
  /** Such as `https://files.example.org`. */
  address: string;
  /** What the organization is called, if the server tells. */
  name: string | null;
  /** Whether what the two say to each other is protected on the way. */
  safe: boolean;
  /** The code, if it was an invitation. */
  invite: string | null;
  /** The code, if it was a link that signs somebody in, as a demo prints them. */
  code: string | null;
}

/** `Offer` in `src/line/together.rs`: who is signed in in another of our apps on this phone. */
export interface Offer {
  address: string;
  name: string | null;
  who: string;
}

/** What came of looking for it. */
export type Answer =
  | ({ is: 'found' } & Found)
  /** Nobody answers. */
  | { is: 'nobody'; address: string }
  /** Somebody does, and it is not one of ours. */
  | { is: 'other'; address: string }
  /** It is ours, and it is too old for this app. */
  | { is: 'server_old'; address: string }
  /** It is ours, and this app is too old for it. */
  | { is: 'app_old'; address: string }
  /** What was typed is no address. */
  | { is: 'no_address' };

export interface Finds {
  find: (text: string) => Promise<Answer>;
  /** This app belongs to that server from now on. */
  belong: (found: Found) => Promise<void>;
  /** Whose sign-in this app could go on with. */
  nextDoor?: () => Promise<Offer | null>;
  /** Goes on with it. Fails if it is over. */
  goOn?: () => Promise<Found>;
}

const hostOf = (address: string): string => {
  try {
    return new URL(address).host;
  } catch {
    return address;
  }
};

/** Goes over the whole window. Belongs in `Ui`, like the pages for signing in. */
export function Where({ app, device, last, finds, onFound }: {
  /** What the app is called. */
  app: string;
  /** `this Mac` */
  device: string;
  /** The address this app belonged to before. */
  last?: string | undefined;
  finds: Finds;
  onFound: (found: Found) => void;
}) {
  const [typed, setTyped] = useState(last ?? '');
  const [open, setOpen] = useState<Found | null>(null);
  const [old, setOld] = useState<{ is: 'server_old' | 'app_old'; address: string } | null>(null);
  const [offer, setOffer] = useState<Offer | null>(null);
  const [wrong, setWrong] = useState<string>();
  const [busy, setBusy] = useState(false);
  const [round, setRound] = useState(0);
  const waits = useRef<string | null>(null);

  useEffect(() => void finds.nextDoor?.().then(setOffer), [finds]);
  const goOn = async () => {
    setBusy(true);
    try {
      if (finds.goOn) onFound(await finds.goOn());
    } catch (e) {
      setWrong(e instanceof Error ? e.message : String(e));
      setOffer((await finds.nextDoor?.()) ?? null);
      setBusy(false);
    }
  };
  const take = async (found: Found) => {
    await finds.belong(found);
    onFound(found);
  };
  /** What is wrong, or nothing if it goes on. */
  const look = async (text: string): Promise<string | undefined> => {
    waits.current = null;
    const answer = await finds.find(text);
    switch (answer.is) {
      case 'found':
        if (answer.safe) await take(answer);
        else setOpen(answer);
        return undefined;
      case 'server_old':
      case 'app_old':
        setOld({ is: answer.is, address: answer.address });
        return undefined;
      case 'other':
        return `Something answers at ${hostOf(answer.address)}, and it is not node.black.`;
      case 'no_address':
        return 'This is no address. One looks like files.example.org.';
      case 'nobody':
        if (navigator.onLine) return `Nobody answers at ${hostOf(answer.address)}. Is it written right, and is the server running?`;
        // It goes on by itself, because there is nothing else to do about it.
        waits.current = text;
        return `${device[0]?.toUpperCase()}${device.slice(1)} has no connection. This goes on by itself when it is back.`;
    }
  };
  useEffect(() => {
    const back = () => {
      const text = waits.current;
      if (text !== null) void look(text).then((wrong) => { if (wrong === undefined) setRound((now) => now + 1); });
    };
    addEventListener('online', back);
    return () => removeEventListener('online', back);
  });

  if (old) {
    const host = hostOf(old.address);
    return (
      <Front
        title={old.is === 'server_old' ? 'The server is too old for this app' : 'This app is too old for the server'}
        note={old.is === 'server_old'
          ? `${host} runs an older node.black, and the two do not understand each other. Whoever runs it has to update it.`
          : `${host} runs a newer node.black, and the two do not understand each other. Update this app, and everything is as it was.`}
      >
        <Act main do={{ label: 'Try again', does: () => { setOld(null); void look(typed); } }} />
        <Act plain do={{ label: 'Use another address', does: () => setOld(null) }} />
      </Front>
    );
  }
  return (
    <Front title={app} note="Where is your node.black?">
      {offer && (
        <>
          <Text>{offer.who || 'Somebody'} is signed in at {offer.name ?? hostOf(offer.address)} in another app.</Text>
          <Act main busy={busy} do={{ label: `Go on as ${offer.who || 'the same person'}`, icon: LogIn, does: () => void goOn() }} />
        </>
      )}
      {wrong && <Strip>{wrong}</Strip>}
      <Form
        key={round}
        fields={[{ id: 'address', name: 'Address or invitation', holds: 'text', required: true, example: 'files.example.org' }]}
        start={{ address: typed }}
        does={open ? 'Go on without protection' : 'Continue'}
        onChange={({ address }) => { setTyped(String(address ?? '')); setOpen(null); waits.current = null; }}
        onSave={async ({ address }) => {
          if (open) return void (await take(open));
          const wrong = await look(String(address));
          return wrong === undefined ? undefined : { address: wrong };
        }}
      >
        {open && <Strip title={`${hostOf(open.address)} is not protected.`}>Anybody on the same network can read what you do there, and take over your sign-in. That is fine at home, and nowhere else.</Strip>}
      </Form>
      <Text quiet small>Whoever runs it knows the address. An invitation is a link, and has it inside.</Text>
    </Front>
  );
}
