// Getting in, and looking after the ways somebody gets in. These are not
// operations, because whoever is at the door is nobody yet.

import type { Connection, User } from './generated.ts';
import { ask, type HttpOptions } from './http.ts';
import { Problem } from './wire.ts';

export interface SignedIn {
  user: User;
  connection: Connection;
}

export interface Ways {
  password: boolean;
  passkeys: { id: string; name: string; made: number }[];
}

/** Everything fails the way a `Wire` does: with a `Problem` if the server said
 * no, and with `Unreachable` if it said nothing. A passkey that the person did
 * not want to use after all fails with the browser's own `NotAllowedError`. */
export function signIn({ base = '', fetch: other }: Pick<HttpOptions, 'base' | 'fetch'> = {}) {
  const send: typeof fetch = other ?? ((...all) => fetch(...all));
  const step = async <T>(name: string, input: object = {}): Promise<T> => {
    const got = await ask(send, `${base}/auth/${name}`, { method: 'POST', body: JSON.stringify(input) });
    return (await got.json()) as T;
  };
  type Asked<Ask> = { id: string; ask: { publicKey: Ask } };

  async function usePasskey<T>(prove: boolean): Promise<T> {
    const { id, ask: { publicKey } } = await step<Asked<PublicKeyCredentialRequestOptionsJSON>>('passkey');
    const used = await navigator.credentials.get({ publicKey: PublicKeyCredential.parseRequestOptionsFromJSON(publicKey) });
    return step('passkey_answer', { id, answer: answered(used), prove });
  }
  async function makePasskey<T>(more: { code?: string; name?: string | undefined }): Promise<T> {
    const { code, name } = more;
    const { id, ask: { publicKey } } = await step<Asked<PublicKeyCredentialCreationOptionsJSON>>('new_passkey', { code });
    const made = await navigator.credentials.create({ publicKey: PublicKeyCredential.parseCreationOptionsFromJSON(publicKey) });
    return step('new_passkey_answer', { id, answer: answered(made), code, name });
  }

  return {
    /** With the name of their folder and a password. */
    password: (user: string, password: string) => step<SignedIn>('password', { user, password }),
    /** With a passkey. The browser asks which. */
    passkey: () => usePasskey<SignedIn>(false),
    /** Whether passkeys work here at all. They need a name for the server. */
    passkeysWork: () => typeof PublicKeyCredential === 'function' && !/^[\d.]+$|:/.test(location.hostname),
    /** Whose invitation this is. It stays valid. */
    invitation: (code: string) => step<{ user: User }>('invitation', { code }),
    /** Uses an invitation, with a new password. */
    accept: (code: string, password: string) => step<SignedIn>('accept', { code, password }),
    /** Uses an invitation, with a new passkey. */
    acceptWithPasskey: (code: string, name?: string) => makePasskey<SignedIn>({ code, name }),
    /** The ways they can get in now. */
    ways: () => step<Ways>('ways'),
    /** Shows once more that it is them, after a `Problem` with `prove`. */
    prove: async (password: string) => void (await step('prove', { password })),
    /** The same with a passkey. */
    proveWithPasskey: async () => void (await usePasskey(true)),
    /** Sets a new password. */
    setPassword: async (password: string, { signOutOthers = false } = {}) => void (await step('set_password', { password, sign_out_others: signOutOthers })),
    /** Adds a passkey. */
    addPasskey: (name?: string) => makePasskey<{ id: string }>({ name }),
    /** Removes one. The last way in stays. */
    removePasskey: async (id: string) => void (await step('remove_passkey', { id })),
    /** Ends this session, on the server as well. */
    signOut: async () => void (await step('sign_out')),
  };
}

function answered(credential: Credential | null): unknown {
  if (credential instanceof PublicKeyCredential) return credential.toJSON();
  throw new Problem({ error: 'refused', why: 'the browser gave no passkey' });
}
