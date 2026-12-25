// How somebody signs in, on their own page.

import { type Auth, proven, useSetup, whyNot } from '@node-black/app';
import { useGoing, type Ways } from '@node-black/client';
import { Act, ActRow, type Acts, Dialog, Form, List, type Row, say, Section, show, useWords } from '@node-black/ui';
import { Fingerprint, KeyRound, LogOut, Plus } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';

const OFFLINE = 'Needs a connection';

export function SigningIn() {
  const { auth, signedOut } = useSetup();
  return auth ? <WaysIn auth={auth} signedOut={signedOut} /> : null;
}

function WaysIn({ auth, signedOut }: { auth: Auth; signedOut: (why?: string) => void }) {
  const { ago } = useWords();
  const { online } = useGoing();
  const [ways, setWays] = useState<Ways | null>(null);
  const look = useCallback(() => { auth.ways().then(setWays, () => {}); }, [auth]);
  useEffect(look, [look, online]);
  if (!ways) return null;
  const not = () => (online ? undefined : OFFLINE);
  /** Does it, asks for proof if need be, and says what went wrong. */
  const change = (does: () => Promise<void>, done: string) => {
    proven(auth, async () => { await does(); return true; }).then((did) => { if (did) { say(done); look(); } }, (e: unknown) => { const why = whyNot(e); if (why) say(why); });
  };
  const rows: Row[] = [
    ...ways.passkeys.map((one): Row => ({ id: one.id, name: one.name, icon: Fingerprint, note: `Passkey, made ${ago(one.made)}` })),
    ...(ways.password ? [{ id: 'password', name: 'Password', icon: KeyRound, note: ways.passkeys.length > 0 ? 'Works without this device' : 'The only way in so far' }] : []),
  ];
  const acts: Acts<Row> = [
    { id: 'way.change', label: 'Change', icon: KeyRound, fits: (on) => on.id === 'password', not, does: () => { show((close) => <SetPassword auth={auth} has onClose={close} onDone={look} />); } },
    { id: 'way.remove', label: 'Remove', fits: (on) => on.id !== 'password', not: () => not() ?? (rows.length === 1 ? 'This is your only way in' : undefined), does: (on) => change(() => auth.removePasskey(on.id), `${on.name} no longer opens your account`) },
  ];
  return (
    <Section title="Signing in">
      <List label="Ways to sign in" rows={rows} acts={acts} />
      <ActRow>
        {auth.passkeysWork() && <Act do={{ label: 'Add a passkey', icon: Plus, not, does: () => change(async () => { await auth.addPasskey(); }, 'This device can open your account now') }} />}
        {!ways.password && <Act do={{ label: 'Set a password', icon: KeyRound, not, does: () => { show((close) => <SetPassword auth={auth} has={false} onClose={close} onDone={look} />); } }} />}
        <Act do={{ label: 'Sign out', icon: LogOut, not, does: () => { auth.signOut().then(() => signedOut(), (e: unknown) => say(whyNot(e) ?? 'That did not work')); } }} />
      </ActRow>
    </Section>
  );
}

function SetPassword({ auth, has, onClose, onDone }: { auth: Auth; has: boolean; onClose: () => void; onDone: () => void }) {
  return (
    <Dialog title={has ? 'A new password' : 'Set a password'} stays onClose={onClose}>
      <Form
        fields={[{ id: 'password', name: 'New password', holds: 'secret', required: true, fills: 'new-password', help: 'At least 10 letters. A few words are better than one with signs in it.' }, { id: 'others', name: 'Sign out everywhere else', holds: 'bool', help: 'Every other browser and device' }]}
        does="Save" onCancel={onClose}
        onSave={async ({ password, others }) => {
          const did = await proven(auth, async () => { await auth.setPassword(String(password), { signOutOthers: others === true }); return true; });
          if (!did) return;
          say(others === true ? 'Your password is new, and everything else is signed out' : 'Your password is new');
          onDone();
          onClose();
        }}
      />
    </Dialog>
  );
}
