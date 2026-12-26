// A vault while somebody looks at it: locked, open for a while, and locked again.
// Nothing of it is kept on the device, and nothing stays in here once it is
// locked. The server decides how long that is.

import { type Auth, proven } from '@node-black/app';
import { type Client, newId, type PasskeySecret, Problem, Unreachable } from '@node-black/client';
import { codeAt, readCodes } from './codes.ts';
import { type Entry, type Hidden, hiddenIn, hiddenOf, join, type Seen, seenOf, sent, UNOPENED } from './entries.ts';
import { ASKS_PASSKEY, canEncrypt, codeOf, publicOf, Unopened } from './keys.ts';
import { MyKey } from './my-key.ts';
import { type Does, Odd, Older, type Said, Sealed } from './sealed.ts';

export interface Item {
  id: string;
  seen: Seen;
  stamp: string;
  made: number;
  changed: number;
  by: string | undefined;
  /** How many earlier versions there are. */
  earlier: number;
}
export interface Earlier {
  id: string;
  seen: Seen;
  changed: number;
  by: string | undefined;
}
export interface Code {
  digits: string;
  until: number;
  every: number;
}
export type Why = 'shown' | 'copied';

export interface Open {
  at: 'open';
  items: readonly Item[];
  /** When it locks, or never. */
  until: number | undefined;
  asks: boolean;
  /** In seconds. */
  within: number;
  sealed: Sealed | undefined;
}
export type State =
  | { at: 'opening' }
  /** `why` if something went wrong, and nothing if it only has to be opened.
   * `older` if this device has seen a later key. */
  | { at: 'locked'; why?: string | undefined; older?: boolean | undefined }
  /** Encrypted, and this browser has no key of theirs. */
  | { at: 'no-key'; hasFile: boolean }
  /** Encrypted, and nobody has let them in yet. */
  | { at: 'waiting'; code: string; hasFile: boolean }
  | Open;

interface Answer {
  sealed: boolean;
  asks: boolean;
  within: number;
  left: number | null;
  entries: { id: string; show: Seen | string; stamp: string; made: number; changed: number; by: string | null; earlier: number }[];
  keys?: Said;
}
/** What the driver keeps of an entry in a vault that it cannot read. */
type Sent = { hide: string };

/** Somebody changed their mind about showing who they are. */
const LEFT = Symbol('left');

export class Session {
  state: State = { at: 'opening' };
  readonly key: MyKey;
  private readonly client: Client;
  private readonly auth: Auth | undefined;
  private readonly ref: string;
  private readonly listeners = new Set<() => void>();
  private timer: ReturnType<typeof setTimeout> | undefined;
  private passkey: PasskeySecret | undefined;
  /** What is known of the keys, also while they are not let in. */
  private said: Said | undefined;
  /** Goes up when an answer that is on its way must not be used. */
  private turn = 0;
  private over = false;

  constructor(client: Client, auth: Auth | undefined, ref: string) {
    this.client = client;
    this.auth = auth;
    this.ref = ref;
    this.key = new MyKey(client);
  }

  subscribe = (tell: () => void): (() => void) => {
    this.listeners.add(tell);
    return () => this.listeners.delete(tell);
  };
  get = (): State => this.state;
  private set(state: State): void {
    this.state = state;
    for (const tell of this.listeners) tell();
  }

  /** Forgets everything that was in it. */
  lock = (why?: string, older?: boolean): void => {
    clearTimeout(this.timer);
    this.turn += 1;
    this.passkey = undefined;
    this.said = undefined;
    if (!this.over) this.set({ at: 'locked', why, older });
  };
  /** Somebody wants it closed, and may be about to leave. The server forgets that
   * they showed who they are, or the next one here could open it again. */
  lockNow = (): void => {
    this.lock();
    this.forgetting = this.auth?.forget().catch(() => {});
  };
  private forgetting: Promise<void> | undefined;
  /** The page is gone. */
  end(): void {
    this.over = true;
    this.lock();
    this.listeners.clear();
  }

  /** Uses an action. With `asks`, whoever is there shows who they are if the
   * server wants that, and gives `LEFT` if they would rather not. */
  private async use<T>(action: string, input: object, { on, reads = false, asks = true }: { on?: string; reads?: boolean; asks?: boolean } = {}): Promise<T | typeof LEFT> {
    const call = { ref: this.ref, action, input, ...(on && { on }) } as never;
    const run = async () => ({ reply: (reads ? await this.client.wire.run('call', call, { provesItself: true }) : await this.client.do('call', call, { quiet: true, waits: false, provesItself: true }).done).reply as T });
    try {
      return (await run()).reply;
    } catch (e) {
      if (!(e instanceof Problem && e.prove) || !asks || !this.auth) throw e;
    }
    const done = await proven(this.auth, run, { question: ASKS_PASSKEY, hears: (secret) => { this.passkey = secret; } });
    if (!done) return LEFT;
    // From now on there is more time.
    if (action !== 'open' && this.state.at === 'open') void this.look();
    return done.reply;
  }
  private readonly does: Does = async (action, input) => {
    const reply = await this.use(action, input);
    if (reply === LEFT) throw new DOMException('they changed their mind', 'AbortError');
    return reply ?? {};
  };

  /** Opens it. Without `asks` only if nobody has to show who they are. */
  async open(asks: boolean): Promise<void> {
    const turn = ++this.turn;
    const was = this.state;
    if (was.at !== 'open') this.set({ at: 'opening' });
    try {
      await this.forgetting;
      const answer = await this.use<Answer>('open', {}, { reads: true, asks });
      if (this.turn !== turn || this.over) return;
      if (answer === LEFT) return this.lock();
      const until = answer.left === null ? undefined : Date.now() + answer.left;
      const next = await this.read(answer, until);
      if (this.turn !== turn || this.over) return;
      clearTimeout(this.timer);
      if (until !== undefined) this.timer = setTimeout(() => this.lock(), Math.max(0, until - Date.now()));
      this.set(next);
    } catch (e) {
      if (this.turn !== turn || this.over) return;
      if (e instanceof Problem && e.prove) return this.lock();
      this.lock(whyNot(e), e instanceof Older);
    }
  }
  /** Somebody knows why the server gives an older key, such as after a backup. */
  async believe(): Promise<void> {
    await Sealed.believe(this.client, this.ref);
    await this.open(true);
  }
  /** Looks again, while it is open. */
  look = (): Promise<void> => (this.state.at === 'open' || this.state.at === 'waiting' ? this.open(false) : Promise.resolve());

  private async read(answer: Answer, until: number | undefined): Promise<State> {
    const item = (seen: Seen, { id, stamp, made, changed, by, earlier }: Answer['entries'][number]): Item => ({ id, seen, stamp, made, changed, by: by ?? undefined, earlier });
    const { asks, within, keys: said } = answer;
    if (!answer.sealed || !said) return { at: 'open', until, asks, within, sealed: undefined, items: answer.entries.map((one) => item(one.show as Seen, one)) };
    this.said = said;
    const hasFile = said.file !== null;
    if (!canEncrypt()) throw new Error('This vault is encrypted, and that needs a page over HTTPS');
    const now = await this.key.find(this.passkey);
    const { me } = said;
    const mine = now && (await publicOf(now));
    const old = me?.box && me.key !== mine ? await this.key.before(me.key) : undefined;
    const identity = old ?? now;
    if (!identity) return { at: 'no-key', hasFile };
    let sealed = await Sealed.open(this.client, this.ref, said, identity, this.does);
    if (old && sealed && mine) {
      // They began again with a new key, and this browser still has the one before.
      // Nobody else has to let them in then, if they may change something here.
      await sealed.becomes(mine);
      const again = await this.use<Answer>('open', {}, { reads: true, asks: false });
      if (again !== LEFT && again.keys) sealed = (await Sealed.open(this.client, this.ref, this.said = again.keys, now, this.does)) ?? sealed;
      await sealed.letIn({ user: this.client.me, key: mine }).catch((e: unknown) => { if (!(e instanceof Problem)) throw e; });
    }
    if (!sealed) return { at: 'waiting', code: codeOf(await publicOf(identity)), hasFile };
    const items = answer.entries.map((one) => item(shown(sealed, one.id, String(one.show)), one));
    return { at: 'open', until, asks, within, sealed, items };
  }

  private get now(): Open {
    if (this.state.at !== 'open') throw new Error('The vault is locked');
    return this.state;
  }

  // Reading.

  /** Everything hidden in an entry, from one that is encrypted. The log says that
   * it was looked at, whatever of it is used. */
  private async hidden(sealed: Sealed, item: string, why: Why, past?: string): Promise<Hidden | null> {
    const got = await this.use<Sent>('reveal', { field: 'all', why, ...(past && { past }) }, { on: item, reads: true });
    return got === LEFT ? null : hiddenOf(sealed.hide(item, got.hide));
  }

  /** One hidden thing, or null if they would rather not show who they are. */
  async reveal(item: string, field: string, why: Why, past?: string): Promise<string | null> {
    const { sealed } = this.now;
    if (sealed) {
      const hide = await this.hidden(sealed, item, why, past);
      return hide && (hiddenIn(hide, field) ?? '');
    }
    const got = await this.use<{ value: unknown }>('reveal', { field, why, ...(past && { past }) }, { on: item, reads: true });
    if (got === LEFT) return null;
    return typeof got.value === 'string' ? got.value : JSON.stringify(got.value, null, 2);
  }

  /** The code of an authenticator app as it is now. */
  async code(item: string, why: Why): Promise<Code | null> {
    const { sealed } = this.now;
    if (sealed) {
      const hide = await this.hidden(sealed, item, why);
      return hide && codeAt(readCodes(hide.totp ?? ''), Date.now());
    }
    const got = await this.use<{ value: string; left: number; every: number }>('reveal', { field: 'code', why }, { on: item, reads: true });
    return got === LEFT ? null : { digits: got.value, until: Date.now() + got.left, every: got.every };
  }

  /** All of an entry, to change it. */
  async whole(item: string, was?: Earlier): Promise<Entry | null> {
    const { sealed, items } = this.now;
    if (sealed) {
      const hide = await this.hidden(sealed, item, 'shown', was?.id);
      const seen = was?.seen ?? items.find((one) => one.id === item)?.seen;
      return hide && seen ? join(seen, hide) : null;
    }
    const got = await this.use<{ entry: Entry }>('reveal', { field: 'all', why: 'shown', ...(was && { past: was.id }) }, { on: item, reads: true });
    return got === LEFT ? null : got.entry;
  }

  async earlier(item: string): Promise<Earlier[] | null> {
    const { sealed } = this.now;
    const got = await this.use<{ versions: { id: string; show: Seen | string; changed: number; by: string | null }[] }>('past', {}, { on: item, reads: true });
    if (got === LEFT) return null;
    return got.versions.map((one) => ({ id: one.id, changed: one.changed, by: one.by ?? undefined, seen: sealed ? shown(sealed, item, String(one.show)) : (one.show as Seen) }));
  }

  /** Some of them or all, to take them somewhere else. */
  async exported(ids: readonly string[] | null): Promise<Entry[] | null> {
    const { sealed } = this.now;
    const got = await this.use<{ entries: { id: string; entry?: Entry; show?: string; hide?: string }[] }>('export', { as: 'entries', ...(ids && { entries: ids }) }, { reads: true });
    if (got === LEFT) return null;
    return got.entries.map((one) => {
      if (one.entry || !sealed) return one.entry ?? UNOPENED;
      // One that does not open is still in there by that name, so that somebody
      // misses it.
      try {
        return join(seenOf(sealed.show(one.id, one.show ?? '')), hiddenOf(sealed.hide(one.id, one.hide ?? '')));
      } catch {
        return UNOPENED;
      }
    });
  }

  // Changing. Each gives false if they would rather not show who they are.

  /** `saved` hears how many are in it, because the rest may still go wrong. */
  async add(entries: readonly Entry[], saved: (many: number) => void = () => {}): Promise<boolean> {
    if (this.now.sealed) return this.write(entries.map((entry) => ({ id: newId(), entry })), saved);
    // The driver takes so many at once.
    for (let i = 0; i < entries.length; i += 1000) {
      const some = entries.slice(i, i + 1000).map(sent);
      if ((await this.use('add_all', { entries: some })) === LEFT) return false;
      saved(i + some.length);
    }
    await this.look();
    return true;
  }

  async change(item: Pick<Item, 'id' | 'stamp'>, before: Entry, entry: Entry): Promise<boolean> {
    if (this.now.sealed) return this.write([{ id: item.id, entry, seen: item.stamp }]);
    const [was, next] = [sent(before), sent(entry)];
    const names = [...new Set([...Object.keys(was), ...Object.keys(next)])].filter((name) => name !== 'sort' && JSON.stringify(was[name]) !== JSON.stringify(next[name]));
    if (names.length === 0) return true;
    const done = await this.use('change', { ...Object.fromEntries(names.map((name) => [name, next[name] ?? null])), seen: item.stamp }, { on: item.id });
    if (done === LEFT) return false;
    await this.look();
    return true;
  }

  /** Encrypted entries. If somebody lost access, there is a new key first. And if
   * somebody else was faster with that, it is done again with theirs. */
  private async write(all: readonly { id: string; entry: Entry; seen?: string }[], saved: (many: number) => void = () => {}): Promise<boolean> {
    // What is saved stays, also if the key is another one for the rest.
    let done = 0;
    try {
      await this.withKeys(async (sealed) => {
        if (await sealed.turnIfSomebodyLeft()) await this.look();
        const { sealed: next } = this.now;
        if (!next) throw new Unopened();
        for (; done < all.length; done = Math.min(done + 200, all.length), saved(done)) await this.does('write', next.sealed(all.slice(done, done + 200)));
      });
    } catch (e) {
      if (e instanceof DOMException && e.name === 'AbortError') return false;
      throw e;
    }
    await this.look();
    return true;
  }
  /** Does something with the keys. If somebody else changed them meanwhile, or who
   * has one, it is done again with what is there then. */
  private async withKeys<T>(does: (sealed: Sealed) => Promise<T>): Promise<T> {
    for (let tries = 1; ; tries++) {
      const { sealed } = this.now;
      if (!sealed) throw new Unopened();
      try {
        return await does(sealed);
      } catch (e) {
        const isKey = e instanceof Problem && e.wrong.error === 'conflict' && /key/.test(e.wrong.what);
        if (!isKey || tries > 3) throw e;
        await this.look();
      }
    }
  }

  /** Gives what brings them back, or null. */
  async remove(ids: readonly string[]): Promise<(() => void) | null> {
    const [first, ...also] = ids;
    if (!first) return null;
    let undo: (() => void) | null = null;
    const run = async () => {
      const it = this.client.do('call', { ref: this.ref, action: 'remove', on: first, input: { also } } as never, { quiet: true, waits: false, provesItself: true });
      await it.done;
      undo = it.undo;
      return true;
    };
    const done = this.auth ? await proven(this.auth, run) : await run();
    if (done) await this.look();
    return undo;
  }

  async rules(input: { within?: number; ask?: true }): Promise<boolean> {
    const done = await this.use('rules', input);
    if (done !== LEFT) await this.look();
    return done !== LEFT;
  }

  // For one that is encrypted.

  async letIn(user: string, key: string): Promise<void> {
    await this.withKeys((sealed) => sealed.letIn({ user, key }));
    await this.look();
  }
  async makeFile(name: string, day: string): Promise<string | null> {
    const text = await this.withKeys((sealed) => sealed.makeFile(name, day));
    if (text) await this.look();
    return text;
  }
  async withFile(text: string): Promise<void> {
    if (!this.said) throw new Error('The vault is locked');
    const identity = (await this.key.find(this.passkey)) ?? (await this.key.begin());
    await Sealed.withFile({ client: this.client, vault: this.ref, said: this.said, identity, does: this.does }, text);
    await this.open(true);
    // Written down inside, by whoever may. Otherwise the next key is not for them.
    const { state } = this;
    const mine = { user: this.client.me, key: await publicOf(identity) };
    if (state.at === 'open' && state.sealed) await this.withKeys((sealed) => sealed.letIn(mine)).catch((e: unknown) => { if (!(e instanceof Problem)) throw e; });
  }
  /** Whether a passkey may have the key. */
  get asksPasskeys(): boolean { return this.auth?.passkeysWork() ?? false; }
  /** Gets the key from a passkey. Gives why not, or nothing if it is there. */
  async withPasskey(): Promise<string | undefined> {
    const secret = await this.auth?.proveWithPasskey(ASKS_PASSKEY);
    if (!secret) return 'This passkey cannot keep a key. Get it from another device.';
    this.passkey = secret;
    await this.open(true);
    return this.state.at === 'no-key' ? 'This passkey does not have your key yet. It gets it once you open a vault with it where that works.' : undefined;
  }
  /** Puts the key behind a passkey. Gives why not, or nothing if it is there. */
  async keepWithPasskey(): Promise<string | undefined> {
    const secret = await this.auth?.proveWithPasskey(ASKS_PASSKEY);
    if (!secret) return 'This passkey cannot keep a key.';
    this.passkey = secret;
    await this.key.find(secret);
    await this.look();
    return undefined;
  }
  /** A new key in place of the one that is lost. Others have to let them in. */
  async beginAgain(): Promise<void> {
    await this.key.begin();
    await this.open(true);
  }
}

/** What is seen of an encrypted entry. One that does not open must not keep
 * everybody out of the others, and somebody can take it out. */
function shown(sealed: Sealed, id: string, text: string): Seen {
  try {
    return seenOf(sealed.show(id, text));
  } catch {
    return seenOf(UNOPENED);
  }
}

export function whyNot(e: unknown): string {
  if (e instanceof Unreachable) return 'A vault opens only with a connection. Nothing of it is kept on this device.';
  if (e instanceof Unopened || e instanceof Odd) return e.message;
  return e instanceof Error ? e.message : String(e);
}
/** Whether somebody only changed their mind. */
export const isLeft = (e: unknown): boolean => e instanceof DOMException && (e.name === 'AbortError' || e.name === 'NotAllowedError');
