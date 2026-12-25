// Signing in and out, and the ways somebody can: `POST /auth/{step}`. A browser
// gets a cookie that no script can read, so nothing is kept here.

import { Problem, Unreachable, type User, type Wrong } from '@node-black/client';

export interface Passkey {
  id: string;
  name: string;
  made: number;
}
export interface SignInWays {
  password: boolean;
  passkeys: readonly Passkey[];
}

export interface Auth {
  password(user: string, password: string): Promise<void>;
  passkey(): Promise<void>;
  /** Who a code is for. */
  invitation(code: string): Promise<User>;
  accept(code: string, password: string): Promise<void>;
  acceptWithPasskey(code: string): Promise<void>;
  ways(): Promise<SignInWays>;
  /** Shows that it is still them, for the next ten minutes. */
  prove(password: string): Promise<void>;
  provePasskey(): Promise<void>;
  setPassword(password: string, signOutOthers: boolean): Promise<void>;
  addPasskey(name: string): Promise<void>;
  removePasskey(id: string): Promise<void>;
  signOut(): Promise<void>;
}

/** Whether this browser can use passkeys at all. */
export const hasPasskeys = (): boolean => typeof PublicKeyCredential !== 'undefined' && 'parseRequestOptionsFromJSON' in PublicKeyCredential;

async function post<T>(step: string, body: Record<string, unknown> = {}): Promise<T> {
  let response: Response;
  try {
    response = await fetch(`/auth/${step}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) });
  } catch {
    throw new Unreachable();
  }
  const said = (await response.json().catch(() => null)) as (Wrong & { message?: string; prove?: boolean }) | null;
  if (response.ok) return said as T;
  if (said && 'error' in said) throw new Problem(said, said.message, said.prove);
  throw new Error(`The server answered with ${response.status}`);
}

interface Asked {
  id: string;
  ask: { publicKey: never };
}
async function use(prove: boolean): Promise<void> {
  const { id, ask } = await post<Asked>('passkey');
  const found = (await navigator.credentials.get({ publicKey: PublicKeyCredential.parseRequestOptionsFromJSON(ask.publicKey) })) as PublicKeyCredential | null;
  if (!found) throw new Error('No passkey was picked');
  await post('passkey_answer', { id, answer: found.toJSON(), prove });
}
async function make(more: Record<string, unknown>, name?: string): Promise<void> {
  const { id, ask } = await post<Asked>('new_passkey', more);
  const made = (await navigator.credentials.create({ publicKey: PublicKeyCredential.parseCreationOptionsFromJSON(ask.publicKey) })) as PublicKeyCredential | null;
  if (!made) throw new Error('No passkey was made');
  await post('new_passkey_answer', { id, answer: made.toJSON(), ...more, ...(name && { name }) });
}

export const httpAuth = (): Auth => ({
  password: (user, password) => post('password', { user, password }),
  passkey: () => use(false),
  invitation: async (code) => (await post<{ user: User }>('invitation', { code })).user,
  accept: (code, password) => post('accept', { code, password }),
  acceptWithPasskey: (code) => make({ code }),
  ways: () => post('ways'),
  prove: (password) => post('prove', { password }),
  provePasskey: () => use(true),
  setPassword: (password, sign_out_others) => post('set_password', { password, sign_out_others }),
  addPasskey: (name) => make({}, name),
  removePasskey: (id) => post('remove_passkey', { id }),
  signOut: () => post('sign_out'),
});

/** Why something with a passkey did not work, in words for people. The browser
 * gives the same error for "cancelled" and "took too long". */
export function whyNot(e: unknown): string | null {
  if (e instanceof DOMException && (e.name === 'NotAllowedError' || e.name === 'AbortError')) return null;
  if (e instanceof DOMException && e.name === 'InvalidStateError') return 'This device has a passkey for you already';
  return e instanceof Error ? e.message : String(e);
}
