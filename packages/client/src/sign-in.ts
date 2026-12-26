// Getting in, and looking after the ways somebody gets in. These are not
// operations, because whoever is at the door is nobody yet. There are no
// passwords.

import type { Connection, Level, Ref, User } from './generated.ts';
import { ask, type HttpOptions } from './http.ts';
import { Problem } from './wire.ts';

export interface SignedIn {
  user: User;
  connection: Connection;
  /** New ones to keep for a bad day, right after an invitation. Shown this once. */
  codes?: string[];
}

/** What anybody may know before they sign in. */
export interface AboutServer {
  ways: string[];
  /** Nobody has come yet. Whoever has the code from the terminal makes the
   * organization. */
  new?: boolean;
  /** Everybody in it is made up, and the terminal has a code for each. */
  demo?: boolean;
}

export interface Ways {
  passkeys: { id: string; name: string; made: number }[];
  /** There can be one. */
  authenticator: { made: number } | null;
  /** How many of the codes they keep are left. */
  codes: number;
}

/** An authenticator app that is about to be added. */
export interface NewAuthenticator {
  id: string;
  /** To type into the app, if it cannot read the picture. */
  secret: string;
  /** Opens an app on the same device. */
  link: string;
  /** The rows of a picture for a camera, with `1` for dark. */
  picture: string[];
}

/** A question for whoever is signed in on another device. */
export interface Beside {
  /** What the picture leads to, short enough to type. */
  code: string;
  /** Never shown. With it, a yes becomes a sign-in. */
  secret: string;
  link: string;
  picture: string[];
  /** How many seconds it works. */
  lasts: number;
}

/** The same question, on that other device. */
export interface Asked {
  /** What is asking: `Safari on a Mac`. */
  name: string;
  /** It is signed in already, and only wants to know that it is still them. */
  proof: boolean;
  /** The address it comes from, and whether that is the network of this device. */
  from: string;
  near: boolean;
}

/** A program that sent somebody here, so that they let it in. */
export interface Asking {
  /** `device` is an app of ours. It signs in as them. */
  kind: 'ai' | 'device';
  /** What it calls itself. Anybody can write any name there. */
  app: string;
  /** The avatar it wants to be, by the name of its folder, and not the person. */
  avatar: string | null;
  /** Who gets the answer. Null for a program on this computer or phone. */
  goes_to: string | null;
}

/** What somebody shows that it is still them. Nothing is enough in a demo. */
export type Proof = { digits: string; next?: string } | { code: string } | Record<string, never>;

/** What only one passkey can work out for this server, always the same for the
 * same question. For encrypting something that opens with the passkey. */
export interface PasskeySecret {
  /** Which passkey it was. */
  id: string;
  secret: Uint8Array;
}

const LOOKS = 1500;

/** Everything fails the way a `Wire` does: with a `Problem` if the server said
 * no, and with `Unreachable` if it said nothing. A passkey that the person did
 * not want to use after all fails with the browser's own `NotAllowedError`. */
export function signIn({ base = '', fetch: other }: Pick<HttpOptions, 'base' | 'fetch'> = {}) {
  const send: typeof fetch = other ?? ((...all) => fetch(...all));
  const step = async <T>(name: string, input: object = {}): Promise<T> => {
    const got = await ask(send, `${base}/auth/${name}`, { method: 'POST', body: JSON.stringify(input) });
    return (await got.json()) as T;
  };
  type Question<Ask> = { id: string; ask: { publicKey: Ask } };

  async function usePasskey<T>(prove: boolean, hears?: (used: Credential | null) => void, question?: Uint8Array): Promise<T> {
    const { id, ask: { publicKey } } = await step<Question<PublicKeyCredentialRequestOptionsJSON>>('passkey');
    const options = PublicKeyCredential.parseRequestOptionsFromJSON(publicKey);
    // The browser does not send this anywhere. It goes to the passkey, and one that
    // cannot do it leaves it out.
    if (question) options.extensions = { ...options.extensions, prf: { eval: { first: question.slice() } } };
    const used = await navigator.credentials.get({ publicKey: options });
    const said = await step<T>('passkey_answer', { id, answer: answered(used), prove });
    hears?.(used);
    return said;
  }
  async function makePasskey<T>(more: { code?: string; name?: string | undefined }): Promise<T> {
    const { code, name } = more;
    const { id, ask: { publicKey } } = await step<Question<PublicKeyCredentialCreationOptionsJSON>>('new_passkey', { code });
    const options = PublicKeyCredential.parseCreationOptionsFromJSON(publicKey);
    // Some passkeys can only work something out later if that was asked for now.
    options.extensions = { ...options.extensions, prf: {} };
    const made = await navigator.credentials.create({ publicKey: options });
    return step('new_passkey_answer', { id, answer: answered(made), code, name });
  }

  return {
    /** What this server is, as far as strangers may know. */
    about: async () => (await (await ask(send, `${base}/auth/about`, { method: 'GET' })).json()) as AboutServer,
    /** With a passkey. The browser asks which. */
    passkey: () => usePasskey<SignedIn>(false),
    /** Whether passkeys work here at all. They need a name for the server, and a
     * protected address or this very computer. */
    passkeysWork: () => typeof PublicKeyCredential === 'function' && isSecureContext && !/^[\d.]+$|:/.test(location.hostname),
    /** With the name of their folder, and what their authenticator app shows.
     * `next` is the code after that, once somebody has been guessing. */
    authenticator: (user: string, digits: string, next?: string) => step<SignedIn>('authenticator', { user, digits, next }),
    /** With one of the codes they kept. It works once. */
    code: (code: string) => step<SignedIn>('code', { code }),
    /** Asks whoever is signed in on another device, with a picture for its camera.
     * `prove` is for somebody who is signed in here already. */
    ask: (prove = false) => step<Beside>('ask', { prove }),
    /** Waits for their answer. A `Problem` if they said no, or took too long. */
    async answer({ code, secret }: Beside, stop: AbortSignal): Promise<void> {
      for (;;) {
        const got = await step<{ waiting?: boolean }>('ask_answer', { code, secret });
        if (!got.waiting) return;
        await new Promise<void>((done, fail) => {
          const timer = setTimeout(done, LOOKS);
          stop.addEventListener('abort', () => { clearTimeout(timer); fail(new DOMException('nobody waits any more', 'AbortError')); }, { once: true });
        });
      }
    },
    /** What is asking with this code, for whoever is signed in here. */
    asked: (code: string) => step<Asked>('asked', { code }),
    /** Says yes or no to it. */
    say: async (code: string, yes: boolean) => void (await step('say', { code, yes })),
    /** Whose invitation this is. It stays valid. `first` if nobody has come yet, so
     * they name the organization. */
    invitation: (code: string) => step<{ user: User; first: boolean }>('invitation', { code }),
    /** Names the organization and its first person. The code stays valid. */
    begin: (code: string, organization: string, name: string) => step<{ user: User }>('begin', { code, organization, name }),
    /** Uses an invitation, with a new passkey. */
    acceptWithPasskey: (code: string, name?: string) => makePasskey<SignedIn>({ code, name }),
    /** An authenticator app to add, with an invitation or for whoever is here. */
    newAuthenticator: (code?: string) => step<NewAuthenticator>('new_authenticator', { code }),
    /** Adds it, once it shows the right code. With an invitation they are in. */
    addAuthenticator: (id: string, digits: string, code?: string) => step<Partial<SignedIn>>('new_authenticator_answer', { id, digits, code }),
    /** The ways they can get in now. */
    ways: () => step<Ways>('ways'),
    /** Shows once more that it is them, after a `Problem` with `prove`. */
    prove: async (proof: Proof) => void (await step('prove', proof)),
    /** The same with a passkey. With a question, gives what the passkey works out
     * for it, if it can. That stays in this browser. */
    async proveWithPasskey(question?: Uint8Array): Promise<PasskeySecret | undefined> {
      let known: PasskeySecret | undefined;
      await usePasskey(true, (used) => { known = secretOf(used); }, question);
      return known;
    },
    /** Adds a passkey. */
    addPasskey: (name?: string) => makePasskey<{ id: string }>({ name }),
    /** Removes one. The last way in stays. */
    removePasskey: async (id: string) => void (await step('remove_passkey', { id })),
    /** Removes the authenticator app. */
    removeAuthenticator: async () => void (await step('remove_authenticator')),
    /** New codes to keep. The old ones are over. */
    newCodes: () => step<{ codes: string[] }>('new_codes'),
    /** Which program wants in, by the `request` in the address of `/connect`. */
    asking: (id: string) => step<Asking>('connect_request', { id }),
    /** Lets it in. Go to the address in the answer then: the program waits there.
     * An app of ours needs no limits, because it is the person. */
    letIn: (id: string, limits: { name?: string; level?: Level; only?: readonly Ref[] | null } = {}) => step<{ go: string }>('connect_answer', { id, yes: true, ...limits }),
    /** Does not. The program hears that too. */
    turnAway: (id: string) => step<{ go: string }>('connect_answer', { id, yes: false }),
    /** Ends this session, on the server as well. */
    signOut: async () => void (await step('sign_out')),
    /** Ends every other browser and device of theirs. */
    signOutOthers: async () => void (await step('sign_out_others')),
  };
}

function secretOf(credential: Credential | null): PasskeySecret | undefined {
  const first = credential instanceof PublicKeyCredential ? credential.getClientExtensionResults().prf?.results?.first : undefined;
  if (!credential || !first) return undefined;
  return { id: credential.id, secret: new Uint8Array(ArrayBuffer.isView(first) ? first.buffer.slice(first.byteOffset, first.byteOffset + first.byteLength) : first) };
}

/** What the server gets. Never what the passkey worked out: whoever has that opens
 * what is encrypted with it. The browser puts it in here by itself. */
export function forServer(said: unknown): unknown {
  if (typeof said !== 'object' || said === null || !('clientExtensionResults' in said)) return said;
  const { prf, ...others } = { ...(said.clientExtensionResults as Record<string, unknown>) };
  void prf;
  return { ...said, clientExtensionResults: others };
}

function answered(credential: Credential | null): unknown {
  if (credential instanceof PublicKeyCredential) return forServer(credential.toJSON());
  throw new Problem({ error: 'refused', why: 'the browser gave no passkey' });
}
