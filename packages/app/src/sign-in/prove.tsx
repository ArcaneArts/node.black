// "Is it still you?" Before somebody changes how they sign in, the server wants
// to see the password or a passkey once more.

import { Problem } from '@node-black/client';
import { Act, Dialog, Form, show, Strip } from '@node-black/ui';
import { Fingerprint } from 'lucide-react';
import { useState } from 'react';
import { type Auth, whyNot } from './auth.ts';

/** Does something, and asks for proof first if the server wants it. Null if they
 * changed their mind. */
export async function proven<T>(auth: Auth, does: () => Promise<T>): Promise<T | null> {
  try {
    return await does();
  } catch (e) {
    if (!(e instanceof Problem && e.prove)) throw e;
  }
  const isThem = await new Promise<boolean>((answer) => {
    show((close) => <Prove auth={auth} onClose={(yes) => { close(); answer(yes); }} />);
  });
  return isThem ? does() : null;
}

function Prove({ auth, onClose }: { auth: Auth; onClose: (isThem: boolean) => void }) {
  const [wrong, setWrong] = useState<string | null>(null);
  return (
    <Dialog title="Is it still you?" onClose={() => onClose(false)}>
      <Form
        fields={[{ id: 'password', name: 'Password', holds: 'secret', required: true, fills: 'current-password' }]} does="It is me" onCancel={() => onClose(false)}
        onSave={async ({ password }) => {
          try {
            await auth.prove(String(password));
          } catch (e) {
            if (e instanceof Problem) return { password: e.message };
            throw e;
          }
          onClose(true);
        }}
      >
        {auth.passkeysWork() && <Act do={{ label: 'Use a passkey', icon: Fingerprint, does: () => { auth.proveWithPasskey().then(() => onClose(true), (e: unknown) => setWrong(whyNot(e))); } }} />}
        {wrong && <Strip tone="attention">{wrong}</Strip>}
      </Form>
    </Dialog>
  );
}
