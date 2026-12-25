// "Is it still you?" Before somebody changes how they sign in, or opens what is
// kept behind this, the server wants a passkey or a code once more.

import { type AboutServer, Problem, type Ways, type Wire } from '@node-black/client';
import { Act, Dialog, Form, Loading, show, Strip } from '@node-black/ui';
import { Fingerprint, KeyRound, Smartphone, StickyNote } from 'lucide-react';
import { useEffect, useState } from 'react';
import { DIGITS, nextDigits } from './app-code.tsx';
import { type Auth, whyNot } from './auth.ts';
import { AskBeside } from './beside.tsx';

/** Does something, and asks for proof first if the server wants it. Null if they
 * changed their mind. */
export async function proven<T>(auth: Auth, does: () => Promise<T>): Promise<T | null> {
  try {
    return await does();
  } catch (e) {
    if (!(e instanceof Problem && e.prove)) throw e;
  }
  return (await isThem(auth)) ? does() : null;
}

/** The same for every operation, so that no screen has to think of it. */
export function withProof(wire: Wire, auth: Auth): Wire {
  const run: Wire['run'] = async (op, input, options) => {
    try {
      return await wire.run(op, input, options);
    } catch (e) {
      if (!(e instanceof Problem && e.prove) || !(await isThem(auth))) throw e;
      return wire.run(op, input, options);
    }
  };
  return Object.assign(Object.create(wire) as Wire, { run });
}

let asking: Promise<boolean> | undefined;
/** Asks once, however many things want to know. */
function isThem(auth: Auth): Promise<boolean> {
  asking ??= new Promise<boolean>((answer) => {
    show((close) => <Prove auth={auth} onClose={(yes) => { close(); answer(yes); }} />, () => answer(false));
  }).finally(() => { asking = undefined; });
  return asking;
}

type How = 'app' | 'code' | 'beside';

function Prove({ auth, onClose }: { auth: Auth; onClose: (isThem: boolean) => void }) {
  const [wrong, setWrong] = useState<string | null>(null);
  const [known, setKnown] = useState<{ ways: Ways; about: AboutServer }>();
  const [how, setHow] = useState<How>();
  const [again, setAgain] = useState(false);
  useEffect(() => {
    Promise.all([auth.ways(), auth.about()]).then(([ways, about]) => setKnown({ ways, about }), (e: unknown) => setWrong(whyNot(e)));
  }, [auth]);
  if (!known) return <Dialog title="Is it still you?" onClose={() => onClose(false)}>{wrong ? <Strip tone="trouble">{wrong}.</Strip> : <Loading />}</Dialog>;
  const { ways, about } = known;
  const passkey = ways.passkeys.length > 0 && auth.passkeysWork();
  // Whatever they have at hand on this device.
  const now: How | undefined = how ?? (passkey || about.demo ? undefined : ways.authenticator ? 'app' : 'beside');
  const run = (does: Promise<void>) => { setWrong(null); does.then(() => onClose(true), (e: unknown) => setWrong(whyNot(e))); };
  const other = (to: How, label: string, icon: typeof KeyRound) => (now === to ? null : <Act plain do={{ label, icon, does: () => setHow(to) }} />);
  return (
    <Dialog title="Is it still you?" onClose={() => onClose(false)}>
      {about.demo && <Act main do={{ label: 'It is me', does: () => run(auth.prove({})) }} />}
      {passkey && <Act main={!about.demo} do={{ label: 'Use a passkey', icon: Fingerprint, does: () => run(auth.proveWithPasskey()) }} />}
      {wrong && <Strip>{wrong}</Strip>}
      {now === 'app' && (
        <Form
          fields={[{ ...DIGITS, name: 'Code from your authenticator app' }, ...nextDigits(again)]} does="It is me" onCancel={() => onClose(false)}
          onSave={async ({ digits, next }) => {
            try {
              await auth.prove({ digits: String(digits), ...(next ? { next: String(next) } : {}) });
            } catch (e) {
              if (!(e instanceof Problem)) throw e;
              if (e.wrong.error === 'refused') setAgain(true);
              return { digits: e.message };
            }
            onClose(true);
            return undefined;
          }}
        />
      )}
      {now === 'code' && (
        <Form
          fields={[{ id: 'code', name: 'A code you kept', holds: 'text', required: true, help: 'It works once' }]} does="It is me" onCancel={() => onClose(false)}
          onSave={async ({ code }) => {
            try {
              await auth.prove({ code: String(code) });
            } catch (e) {
              if (e instanceof Problem) return { code: e.message };
              throw e;
            }
            onClose(true);
            return undefined;
          }}
        />
      )}
      {now === 'beside' && <AskBeside auth={auth} prove onYes={() => onClose(true)} />}
      {ways.authenticator && other('app', 'Use my authenticator app', KeyRound)}
      {other('beside', auth.outside ? 'Use the browser or another device' : 'Use another device', Smartphone)}
      {ways.codes > 0 && !about.demo && other('code', 'Use a code I kept', StickyNote)}
    </Dialog>
  );
}
