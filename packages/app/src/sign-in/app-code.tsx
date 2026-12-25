// An authenticator app: adding one, and typing what it shows.

import { type NewAuthenticator, Problem } from '@node-black/client';
import { Act, Copy, type Field, Form, Loading, Scan, Strip, Text } from '@node-black/ui';
import { Smartphone } from 'lucide-react';
import { useEffect, useState } from 'react';
import { type Auth, whyNot } from './auth.ts';

/** What the app shows. */
export const DIGITS: Field = { id: 'digits', name: 'Code', holds: 'text', required: true, fills: 'one-time-code', example: '123 456' };

/** The one after it. Asked for once a code did not work, because the right one
 * alone is not enough while somebody is guessing. */
export const nextDigits = (shown: boolean): Field[] => (shown ? [{ id: 'next', name: 'The code after that', holds: 'text', fills: 'one-time-code', help: 'If the first one is right and does not work, somebody may be guessing at your account. Wait for the app to show another one, and type that here.' }] : []);

const isTouch = (): boolean => typeof matchMedia === 'function' && matchMedia('(pointer: coarse)').matches;

/** Adds one. `code` is an invitation, for somebody who has no way in yet. Then
 * `onAdded` gets the codes to keep. */
export function AddApp({ auth, code, onAdded, onCancel }: { auth: Auth; code?: string; onAdded: (codes: readonly string[]) => void; onCancel?: () => void }) {
  const [made, setMade] = useState<NewAuthenticator>();
  const [wrong, setWrong] = useState<string | null>(null);
  useEffect(() => {
    let wanted = true;
    auth.newAuthenticator(code).then((it) => { if (wanted) setMade(it); }, (e: unknown) => { if (wanted) setWrong(whyNot(e)); });
    return () => { wanted = false; };
  }, [auth, code]);
  if (wrong) return <Strip tone="trouble">{wrong}.</Strip>;
  if (!made) return <Loading />;
  // A phone cannot scan its own screen, so there the link comes first.
  const here = isTouch();
  return (
    <>
      {here && <Act main do={{ label: 'Open my authenticator app', icon: Smartphone, does: () => { if (auth.outside) void auth.outside(made.link); else location.href = made.link; } }} />}
      <Text>{here ? 'Or type this key into it:' : 'Scan this with an authenticator app, such as the one in your password manager or on your phone. Or type this key into it:'}</Text>
      {!here && <Scan rows={made.picture} label="Adds this account to an authenticator app" />}
      <Copy text={made.secret.replace(/(.{4})(?=.)/g, '$1 ')} />
      <Form
        fields={[{ ...DIGITS, name: 'What the app shows now' }]} does="Continue" {...(onCancel && { onCancel })}
        onSave={async ({ digits }) => {
          try {
            const { codes = [] } = await auth.addAuthenticator(made.id, String(digits), code);
            onAdded(codes);
          } catch (e) {
            if (e instanceof Problem) return { digits: e.message };
            throw e;
          }
          return undefined;
        }}
      />
    </>
  );
}
