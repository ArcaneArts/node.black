// How somebody signs in, on their own page.

import { AddApp, type Auth, proven, useLinks, useSetup, whyNot } from '@node-black/app';
import { useGoing, type Ways } from '@node-black/client';
import { Act, ActRow, type Acts, Codes, Dialog, List, type Row, say, Section, show, Text, useWords } from '@node-black/ui';
import { Fingerprint, KeyRound, LogOut, Plus, Smartphone, StickyNote } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { TypeCode } from './beside.tsx';

const OFFLINE = 'Needs a connection';
const APP = 'authenticator';
const CODES = 'codes';

export function SigningIn({ handle }: { handle: string }) {
  const { auth, signedOut } = useSetup();
  return auth ? <WaysIn auth={auth} handle={handle} signedOut={signedOut} /> : null;
}

function WaysIn({ auth, handle, signedOut }: { auth: Auth; handle: string; signedOut: (why?: string) => void }) {
  const { ago } = useWords();
  const { online } = useGoing();
  const [ways, setWays] = useState<Ways | null>(null);
  const look = useCallback(() => { auth.ways().then(setWays, () => {}); }, [auth]);
  useEffect(look, [look, online]);
  const not = () => (online ? undefined : OFFLINE);
  // Also without a connection, or an app could never leave a server that is gone.
  const out = <Act do={{ label: 'Sign out', icon: LogOut, not: auth.elsewhere ? undefined : not, does: () => { auth.signOut().then(() => signedOut(), (e: unknown) => say(whyNot(e) ?? 'That did not work')); } }} />;
  if (!ways) return !online && auth.elsewhere ? <Section title="Signing in"><ActRow>{out}</ActRow></Section> : null;
  const wrong = (e: unknown) => { const why = whyNot(e); if (why) say(why); };
  /** Does it, asks for proof if need be, and says what went wrong. */
  const change = (does: () => Promise<void>, done: string) => {
    proven(auth, async () => { await does(); return true; }).then((did) => { if (did) { say(done); look(); } }, wrong);
  };
  const newCodes = () => {
    proven(auth, () => auth.newCodes()).then((it) => {
      if (!it) return;
      look();
      show((close) => <NewCodes codes={it.codes} handle={handle} onClose={close} />);
    }, wrong);
  };
  /** Shown once they proved who they are, so nobody types a code for nothing. */
  const addApp = () => {
    proven(auth, () => auth.newAuthenticator()).then((it) => { if (it) show((close) => <NewApp auth={auth} has={ways.authenticator !== null} onClose={close} onDone={look} />); }, wrong);
  };
  const last = ways.passkeys.length + (ways.authenticator ? 1 : 0) === 1;
  const rows: Row[] = [
    ...ways.passkeys.map((one): Row => ({ id: one.id, name: one.name, icon: Fingerprint, note: `Passkey, made ${ago(one.made)}` })),
    ...(ways.authenticator ? [{ id: APP, name: 'Authenticator app', icon: KeyRound, note: `Added ${ago(ways.authenticator.made)}` }] : []),
    { id: CODES, name: 'Codes to keep', icon: StickyNote, note: ways.codes === 0 ? 'None are left' : `${ways.codes} left, for when you lose everything else` },
  ];
  const isWay = (on: Row) => on.id !== CODES;
  const acts: Acts<Row> = [
    { id: 'way.new_codes', label: 'Make new ones', icon: StickyNote, fits: (on) => on.id === CODES, not, does: newCodes },
    { id: 'way.change', label: 'Use another app', icon: KeyRound, fits: (on) => on.id === APP, not, does: addApp },
    {
      id: 'way.remove', label: 'Remove', fits: isWay, not: () => not() ?? (last ? 'This is your only way in' : undefined),
      does: (on) => (on.id === APP ? change(() => auth.removeAuthenticator(), 'The app does not let you in any more') : change(() => auth.removePasskey(on.id), `${on.name} does not let you in any more`)),
    },
  ];
  return (
    <Section title="Signing in">
      <List label="Ways to sign in" rows={rows} acts={acts} />
      <ActRow>
        {auth.passkeysWork() && <Act do={{ label: 'Add a passkey', icon: Plus, not, does: () => change(async () => { await auth.addPasskey(); }, 'This device lets you in now') }} />}
        {!ways.authenticator && <Act do={{ label: 'Add an authenticator app', icon: KeyRound, not, does: addApp }} />}
        <Act do={{ label: 'Let a device in', icon: Smartphone, not, does: () => { show((close) => <TypeCode onClose={close} />); } }} />
        <Act do={{ label: 'Sign out everywhere else', not, does: () => change(() => auth.signOutOthers(), 'Every other browser and device is signed out') }} />
        {out}
      </ActRow>
    </Section>
  );
}

function NewApp({ auth, has, onClose, onDone }: { auth: Auth; has: boolean; onClose: () => void; onDone: () => void }) {
  return (
    <Dialog title={has ? 'Another authenticator app' : 'Add an authenticator app'} stays onClose={onClose}>
      <AddApp auth={auth} onCancel={onClose} onAdded={() => { say(has ? 'Only the new app works now' : 'The app lets you in now'); onDone(); onClose(); }} />
    </Dialog>
  );
}

function NewCodes({ codes, handle, onClose }: { codes: readonly string[]; handle: string; onClose: () => void }) {
  const links = useLinks();
  return (
    <Dialog title="Your new codes" stays onClose={onClose} foot={<Act main do={{ label: 'I have them', does: onClose }} />}>
      <Text>Each lets you in once. The ones from before are over.</Text>
      <Codes codes={codes} file={`node.black codes of ${handle}.txt`} about={`Codes of ${handle} for ${links.to('/')}. Each works once.`} />
    </Dialog>
  );
}
