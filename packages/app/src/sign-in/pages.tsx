// The pages before the app: signing in, and accepting an invitation.

import { Problem, type User } from '@node-black/client';
import { Act, type Field, Form, Front, Loading, Strip, Text, type Values } from '@node-black/ui';
import { Fingerprint, KeyRound } from 'lucide-react';
import { useEffect, useState } from 'react';
import { type Auth, whyNot } from './auth.ts';

/** A button for a passkey, with what went wrong under it. */
function WithPasskey({ auth, label, run, main = false }: { auth: Auth; label: string; run: () => Promise<void>; main?: boolean }) {
  const [wrong, setWrong] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  if (!auth.passkeysWork()) return null;
  return (
    <>
      <Act busy={busy} main={main} do={{ label, icon: Fingerprint, does: () => { setBusy(true); setWrong(null); run().catch((e: unknown) => setWrong(whyNot(e))).finally(() => setBusy(false)); } }} />
      {wrong && <Strip tone="attention">{wrong}</Strip>}
    </>
  );
}

const PASSWORD: Field = { id: 'password', name: 'Password', holds: 'secret', required: true, fills: 'current-password' };

export function SignIn({ auth, onIn, why }: { auth: Auth; onIn: () => void; why?: string | undefined }) {
  return (
    <Front title="Sign in" {...(why && { note: why })}>
      <Form
        fields={[{ id: 'user', name: 'Name', holds: 'text', required: true, fills: 'username', help: 'The short one you picked, such as sam' }, PASSWORD]}
        does="Sign in"
        onSave={async ({ user, password }) => {
          try {
            await auth.password(String(user).trim(), String(password));
          } catch (e) {
            if (e instanceof Problem) return { password: e.message };
            throw e;
          }
          onIn();
        }}
      />
      <WithPasskey auth={auth} label="Use a passkey" run={async () => { await auth.passkey(); onIn(); }} />
      <Text quiet small>No way in? Whoever manages users can send you a new invitation.</Text>
    </Front>
  );
}

export function Accept({ auth, code, onIn }: { auth: Auth; code: string; onIn: () => void }) {
  const [user, setUser] = useState<User | null>(null);
  const [wrong, setWrong] = useState<string | null>(null);
  const [withPassword, setWithPassword] = useState(!auth.passkeysWork());
  useEffect(() => {
    auth.invitation(code).then(({ user: found }) => setUser(found), (e: unknown) => setWrong(e instanceof Problem && e.wrong.error === 'not_found' ? 'This invitation was used already, or it is too old.' : (whyNot(e) ?? 'This invitation cannot be read.')));
  }, [auth, code]);
  if (wrong) return <Front title="This link does not work" note={`${wrong} Ask whoever sent it for a new one.`} />;
  if (!user) return <Front title="Opening your invitation"><Loading /></Front>;
  return (
    <Front title={`Welcome, ${user.name}`} note={withPassword ? `You sign in as ${user.handle}, with a password you choose now.` : 'A passkey is the easiest way in: your fingerprint, your face, or the code of this device. Nobody can guess or steal it.'}>
      {withPassword ? (
        <Form
          fields={[{ id: 'user', name: 'Name', holds: 'text', fills: 'username', locked: true }, { id: 'password', name: 'Password', holds: 'secret', required: true, fills: 'new-password', help: 'At least 10 letters. A few words are better than one with signs in it.' }]}
          start={{ user: user.handle }} does="Start"
          onSave={async ({ password }: Values) => {
            try {
              await auth.accept(code, String(password));
            } catch (e) {
              if (e instanceof Problem) return { password: e.message };
              throw e;
            }
            onIn();
          }}
        />
      ) : <WithPasskey auth={auth} main label="Make a passkey" run={async () => { await auth.acceptWithPasskey(code); onIn(); }} />}
      {auth.passkeysWork() && <Act plain do={{ label: withPassword ? 'Use a passkey instead' : 'Use a password instead', icon: withPassword ? Fingerprint : KeyRound, does: () => setWithPassword(!withPassword) }} />}
    </Front>
  );
}
