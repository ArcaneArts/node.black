// Asking the device beside this one: a picture for the camera of a phone that is
// signed in, or for an app the browser of the same device. Somebody says yes there,
// and this one goes on.

import type { Beside } from '@node-black/client';
import { Act, Scan, Strip, Text } from '@node-black/ui';
import { ExternalLink } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { type Auth, whyNot } from './auth.ts';

/** Shows it and waits. `prove` is for somebody who is signed in here already. */
export function AskBeside({ auth, prove = false, onYes }: { auth: Auth; prove?: boolean; onYes: () => void }) {
  const [asked, setAsked] = useState<Beside>();
  const [wrong, setWrong] = useState<string | null>(null);
  const [round, setRound] = useState(0);
  const yes = useRef(onYes);
  yes.current = onYes;
  useEffect(() => {
    const stop = new AbortController();
    setAsked(undefined);
    setWrong(null);
    const go = async () => {
      const beside = await auth.ask(prove);
      if (stop.signal.aborted) return;
      setAsked(beside);
      await auth.answer(beside, stop.signal);
      if (!stop.signal.aborted) yes.current();
    };
    go().catch((e: unknown) => { if (!stop.signal.aborted) setWrong(whyNot(e) ?? 'That did not work'); });
    return () => stop.abort();
  }, [auth, prove, round]);
  if (wrong) return <Strip tone="trouble" act={{ label: 'New code', does: () => setRound(round + 1) }}>{wrong}.</Strip>;
  const { outside } = auth;
  return (
    <>
      {outside && asked && <Act main do={{ label: 'Open the browser', icon: ExternalLink, does: () => { outside(asked.link).catch((e: unknown) => setWrong(whyNot(e))); } }} />}
      <Scan rows={asked?.picture} code={asked?.code} label={prove ? 'Shows that it is you' : 'Signs this device in'} />
      <Text quiet small>{outside
        ? 'Say yes in the browser and come back. Or scan this with another device where you are signed in.'
        : 'Point the camera of a phone at this where you are signed in, and say yes there. Without a camera, open your own page on it, choose Let a device in, and type the code.'}</Text>
    </>
  );
}
