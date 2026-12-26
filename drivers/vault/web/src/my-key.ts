// Your own key, for vaults that are encrypted end to end. It is in this browser,
// behind a key that the browser gives to nobody. It is with the account, behind
// each passkey that can do that. And it goes from one device to another when
// somebody compares two codes. `docs/VAULT.md` has the table.

import type { Client, PasskeySecret } from '@node-black/client';
import { codeOf, lockIdentity, newIdentity, publicOf, unlockIdentity, Unopened, unwrapIdentity, wrapIdentity } from './keys.ts';

/** What this browser keeps. */
interface Kept {
  by: CryptoKey;
  iv: Uint8Array;
  text: ArrayBuffer;
}
/** Another device of yours that wants the key. */
export interface Wish {
  id: string;
  /** What it says it is: `Safari on a Mac`. */
  name: string;
  key: string;
  code: string;
  at: number;
}
type Choices = Readonly<Record<string, unknown>>;

const PUBLIC = 'vault/public';
const ASK = 'vault/ask/';
const GIVE = 'vault/give/';
/** Nobody stands in front of two devices for longer. */
const LASTS = 15 * 60_000;

const utf8 = new TextEncoder();
const hex = (bytes: ArrayBuffer): string => [...new Uint8Array(bytes)].map((byte) => byte.toString(16).padStart(2, '0')).join('');
/** Where the key is kept behind one passkey. Names of choices have small letters. */
const behind = async (passkey: string): Promise<string> => `vault/key/${hex(await crypto.subtle.digest('SHA-256', utf8.encode(passkey))).slice(0, 32)}`;

export class MyKey {
  private readonly client: Client;
  constructor(client: Client) {
    this.client = client;
  }

  private get place() { return this.client.place('vault'); }
  private async choices(): Promise<Choices> { return (await this.client.ask('get_choices', {})).values as Choices; }
  private async choose(values: Record<string, unknown>): Promise<void> {
    await this.client.do('set_choices', { values } as never, { quiet: true, waits: false }).done;
  }

  private async here(name = 'key'): Promise<string | undefined> {
    try {
      const kept = (await this.place.get(name)) as Kept | undefined;
      if (!kept) return undefined;
      return new TextDecoder().decode(await crypto.subtle.decrypt({ name: 'AES-GCM', iv: kept.iv.slice() }, kept.by, kept.text));
    } catch {
      // It was damaged, or this browser cannot keep one.
      return undefined;
    }
  }

  private async keep(identity: string): Promise<void> {
    // The one before stays, or a vault that only it opens would be lost.
    const was = await this.here();
    if (was && was !== identity) await this.place.set(`key ${await publicOf(was)}`, await this.place.get('key'));
    const by = await crypto.subtle.generateKey({ name: 'AES-GCM', length: 256 }, false, ['encrypt', 'decrypt']);
    const iv = crypto.getRandomValues(new Uint8Array(12));
    const text = await crypto.subtle.encrypt({ name: 'AES-GCM', iv }, by, utf8.encode(identity));
    await this.place.set('key', { by, iv, text } satisfies Kept);
  }

  /** The key, made if there never was one. Nothing if there is one that this
   * browser has no way to. */
  async find(passkey?: PasskeySecret): Promise<string | undefined> {
    const choices = await this.choices();
    const known = choices[PUBLIC];
    let mine = await this.here();
    // Somebody began again on another device, and this one is over.
    if (mine && known !== undefined && known !== (await publicOf(mine))) mine = undefined;
    if (!mine && passkey) {
      const locked = choices[await behind(passkey.id)];
      const found = typeof locked === 'string' ? await Promise.resolve().then(() => unlockIdentity(passkey.secret, this.client.me, locked)).catch(() => undefined) : undefined;
      if (found && (await publicOf(found)) === known) await this.keep(mine = found);
    }
    if (!mine && known === undefined) mine = await this.begin();
    if (mine && passkey) {
      const name = await behind(passkey.id);
      if (choices[name] === undefined || known === undefined) await this.choose({ [name]: lockIdentity(passkey.secret, this.client.me, mine) });
    }
    return mine;
  }

  /** A key that this browser has or had, by its public half. What the account says
   * can be changed by whatever may use it, such as an AI. So as long as a vault
   * opens for a key that is here, that one counts. */
  async before(key: string): Promise<string | undefined> {
    for (const name of ['key', `key ${key}`]) {
      const one = await this.here(name);
      if (one && (await publicOf(one)) === key) return one;
    }
    return undefined;
  }

  /** A new one. Every vault has to let them in again. */
  async begin(): Promise<string> {
    const mine = await newIdentity();
    await this.keep(mine);
    const old = Object.keys(await this.choices()).filter((name) => name.startsWith('vault/key/'));
    await this.choose({ ...Object.fromEntries(old.map((name) => [name, null])), [PUBLIC]: await publicOf(mine) });
    return mine;
  }

  // From one device to another.

  /** Asks the other devices. Gives the code to compare, and the key once somebody
   * said yes there. */
  async ask(name: string, stop: AbortSignal): Promise<{ code: string; key: Promise<string> }> {
    const mine = await newIdentity();
    const key = await publicOf(mine);
    const id = hex(crypto.getRandomValues(new Uint8Array(8)).buffer);
    await this.choose({ [ASK + id]: { name, key, at: Date.now() } });
    const over = () => this.choose({ [ASK + id]: null, [GIVE + id]: null }).catch(() => {});
    const wait = async (): Promise<string> => {
      try {
        for (;;) {
          if (stop.aborted) throw new DOMException('nobody waits any more', 'AbortError');
          const choices = await this.choices();
          const given = choices[GIVE + id];
          if (typeof given === 'string') {
            const got = await unwrapIdentity(mine, given);
            if ((await publicOf(got)) !== choices[PUBLIC]) throw new Unopened('This is not your key');
            await this.keep(got);
            return got;
          }
          await new Promise((done) => setTimeout(done, 2000));
        }
      } finally {
        void over();
      }
    };
    return { code: codeOf(key), key: wait() };
  }

  /** Which of your devices ask, for one that has the key. */
  static wishes(choices: Choices, now: number): Wish[] {
    return Object.entries(choices).flatMap(([name, value]): Wish[] => {
      if (!name.startsWith(ASK) || typeof value !== 'object' || value === null) return [];
      const { name: called, key, at } = value as { name?: unknown; key?: unknown; at?: unknown };
      if (typeof key !== 'string' || !/^age1[0-9a-z]+$/.test(key) || typeof at !== 'number' || Math.abs(now - at) > LASTS || choices[GIVE + name.slice(ASK.length)] !== undefined) return [];
      return [{ id: name.slice(ASK.length), name: typeof called === 'string' ? called.slice(0, 80) : 'A device', key, code: codeOf(key), at }];
    });
  }

  /** Gives it to one of them. */
  async give(wish: Wish, identity: string): Promise<void> {
    await this.choose({ [GIVE + wish.id]: await wrapIdentity(wish.key, identity) });
  }
  async refuse(wish: Wish): Promise<void> {
    await this.choose({ [ASK + wish.id]: null });
  }
}
