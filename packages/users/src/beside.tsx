// A device beside this one wants in. Somebody scanned the picture it shows, or typed
// the code, and sees here what it is before they say yes. Anybody can show somebody
// a picture, so no is as easy as yes.

import { go, proven, toPath, useMe, useRoute, useSetup, whyNot } from '@node-black/app';
import type { Asked } from '@node-black/client';
import { Act, ActRow, Dialog, Facts, Form, Front, Go, Loading, Strip, Text } from '@node-black/ui';
import { ExternalLink } from 'lucide-react';
import { useEffect, useState } from 'react';

const toLetIn = (code: string) => `/let-in?${new URLSearchParams({ code })}`;

export default function LetDeviceIn() {
  const { auth } = useSetup();
  const me = useMe();
  const code = useRoute().query.get('code') ?? '';
  const [asked, setAsked] = useState<Asked | null>(null);
  const [wrong, setWrong] = useState<string | null>(null);
  const [done, setDone] = useState<'in' | 'out' | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let wanted = true;
    auth?.asked(code).then((it) => { if (wanted) setAsked(it); }, (e: unknown) => { if (wanted) setWrong(whyNot(e)); });
    return () => { wanted = false; };
  }, [auth, code]);

  const home = <Text><Go to={toPath('/')}>Open node.black</Go></Text>;
  if (!auth) return <Front title="Nothing was let in" note="Signing in happens somewhere else here.">{home}</Front>;
  if (done) return <Front title={done === 'in' ? 'Done' : 'It stays out'} note={done === 'in' ? `${asked?.name} goes on by itself. You can close this page.` : 'Whoever asked hears that you said no.'}>{home}</Front>;
  if (!asked || !me) return wrong ? <Front title="Nothing was let in" note={`${wrong}.`}>{home}</Front> : <Front title="One moment"><Loading /></Front>;
  const answer = (yes: boolean) => {
    setBusy(true);
    setWrong(null);
    proven(auth, async () => { await auth.say(code, yes); return true; })
      .then((did) => { if (did) setDone(yes ? 'in' : 'out'); }, (e: unknown) => setWrong(whyNot(e)))
      .finally(() => setBusy(false));
  };
  return (
    <Front
      title={asked.proof ? 'Is this you?' : `Sign in ${asked.name}?`}
      note={asked.proof ? `${asked.name} is signed in as you, and wants to know that it is still you.` : `It is signed in as you then, ${me.user.name}, and can do everything you can.`}
    >
      <Facts facts={[{ name: 'What', value: asked.name }, { name: 'Where', value: asked.near ? `The same network as this device (${asked.from})` : `Another network (${asked.from})` }]} />
      <Strip tone="attention">{asked.near ? 'Only say yes if you see this code on a screen in front of you.' : 'It is not in the network of this device. Only say yes if it is in front of you, and never because somebody asked you to.'}</Strip>
      {wrong && <Strip tone="trouble">{wrong}.</Strip>}
      <ActRow><Act do={{ label: 'No', does: () => answer(false) }} /><Act main busy={busy} do={{ label: asked.proof ? 'It is me' : 'Sign it in', does: () => answer(true) }} /></ActRow>
    </Front>
  );
}

/** For a device without a camera, or one that did not read the picture. */
export function TypeCode({ onClose }: { onClose: () => void }) {
  return (
    <Dialog title="Let a device in" onClose={onClose}>
      <Text>It shows a code under its picture. The camera of a phone can read the picture instead.</Text>
      <Form
        fields={[{ id: 'code', name: 'Code', holds: 'text', required: true, example: 'K7QF-93MD' }]} does="Continue" onCancel={onClose}
        onSave={({ code }) => { onClose(); go(toLetIn(String(code).trim())); }}
      />
    </Dialog>
  );
}

/** Somebody scanned the picture with the camera of a phone, which opens a browser.
 * If they are signed in in our app instead, it goes on there. */
export function OpenInApp({ code }: { code: string }) {
  return <Act do={{ label: 'I am signed in in the app', icon: ExternalLink, does: () => { location.href = `nbk-main:${toLetIn(code)}`; } }} />;
}
