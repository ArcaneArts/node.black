// A vault that is encrypted end to end, once somebody can open it: its keys, who
// has them, and changing them when somebody lost access. The server does what it
// is told here and can read none of it. It may also lie, so whatever it says about
// keys is compared with what is written down inside.

import type { Answer, Client, Ref } from '@node-black/client';
import { type Entry, type Hidden, type Seen, split } from './entries.ts';
import { codeOf, follow, type Keys, makeBox, makeLink, nameOf, newIdentity, newKey, openBox, publicOf, readIdentity, seal, unseal, Unopened } from './keys.ts';

interface Holder { user: string; key: string; gen: number | null; had: number | null; at?: number | null }

/** What the driver says about the keys of a vault. */
export interface Said {
  gen: number;
  people: string;
  me: { key: string; box: string | null; gen: number | null } | null;
  /** Whoever left a public key, and when. Without a generation they wait to be let
   * in, and `had` is the last one they had a key of, which they still know. */
  holders: Holder[];
  links: { gen: number; link: string }[];
  file: { key: string; box: string } | null;
}
/** Who has a key, as somebody with one wrote it down. */
interface People {
  users: Readonly<Record<string, string>>;
  file?: string | undefined;
}
/** Uses an action of the vault. Null if they did not want to show who they are. */
export type Does = (action: string, input: Record<string, unknown>) => Promise<unknown>;

/** The server says something about the keys that cannot be. */
export class Odd extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'Odd';
  }
}

/** This device has seen a later key. Either the server lies, or it was brought back
 * from a backup, or somebody took the later key back. Only a person knows which. */
export class Older extends Odd {
  constructor(message: string) {
    super(`${message} That is right if the server was brought back from a backup, or if somebody took a new key of this vault back, and only then.`);
    this.name = 'Older';
  }
}

/** Somebody who wants to be let in. */
export interface Knocks {
  user: string;
  key: string;
  code: string;
  /** They were in already, with another key. */
  again: boolean;
}

const VAULT = 'vault';

/** Who can open a vault, and since when that is the same person. */
type Access = ReadonlyMap<string, number>;
/** Whether whoever left this key can still open it, and nobody else signs in as them
 * by now. */
const isStill = ({ user, at }: Pick<Holder, 'user' | 'at'>, access: Access): boolean => { const since = access.get(user); return since !== undefined && (at ?? 0) >= since; };

export class Sealed {
  readonly vault: string;
  readonly me: string;
  readonly identity: string;
  readonly said: Said;
  readonly keys: Keys;
  private readonly people: People;
  private readonly client: Client;
  private readonly does: Does;

  private constructor(it: Pick<Sealed, 'vault' | 'me' | 'identity' | 'said' | 'keys'> & { people: People; client: Client; does: Does }) {
    this.vault = it.vault;
    this.me = it.me;
    this.identity = it.identity;
    this.said = it.said;
    this.keys = it.keys;
    this.people = it.people;
    this.client = it.client;
    this.does = it.does;
  }

  /** Opens it, or null if nobody has let them in yet. Then their public key is
   * there, for whoever can. */
  static async open(client: Client, vault: string, said: Said, identity: string, does: Does): Promise<Sealed | null> {
    const { me } = client;
    const mine = await publicOf(identity);
    if (said.me?.key !== mine) {
      await does('knock', { key: mine });
      return null;
    }
    if (said.me.box === null) return null;
    const { gen, key } = await openBox(identity, said.me.box, { vault, for: me });
    if (gen !== said.gen) throw new Odd('The server says that this vault has another key than the one you were given.');
    const keys = follow(vault, gen, key, said.links);
    await remember(client, vault, gen, keys);
    return new Sealed({ vault, me, identity, said, keys, people: peopleIn(keys, vault, said, { users: { [me]: mine } }), client, does });
  }
  /** A person says that the older key is right. */
  static async believe(client: Client, vault: string): Promise<void> { await client.place('vault').remove(`seen ${vault}`); }

  private get key(): Uint8Array {
    const key = this.keys.get(this.said.gen);
    if (!key) throw new Unopened();
    return key;
  }

  show(id: string, sealed: string): Seen { return unseal(this.keys, { vault: this.vault, id, part: 'show' }, sealed) as Seen; }
  hide(id: string, sealed: string): Hidden { return unseal(this.keys, { vault: this.vault, id, part: 'hide' }, sealed) as Hidden; }

  /** What the driver gets for entries that are new or changed. */
  sealed(all: readonly { id: string; entry: Entry; seen?: string | undefined }[]): Record<string, unknown> {
    const { gen } = this.said;
    return {
      gen,
      entries: all.map(({ id, entry, seen }) => {
        const { show, hide } = split(entry);
        return { id, seen, show: seal(gen, this.key, { vault: this.vault, id, part: 'show' }, show), hide: seal(gen, this.key, { vault: this.vault, id, part: 'hide' }, hide) };
      }),
    };
  }

  private list(people: People, gen = this.said.gen, key = this.key): string {
    return seal(gen, key, { vault: this.vault, id: VAULT, part: 'people' }, people);
  }

  // Who has a key.

  /** Everybody who can open it now, and since when that is the same person. An avatar
   * that is turned off or that nobody signs in to can open nothing of this. */
  private async withAccess(): Promise<Access> {
    // Asked now, and never from what this device remembers.
    const { users } = await this.client.wire.run('get_access', { ref: this.vault as Ref });
    const since = new Map<string, number>();
    for (let after: string | null = null; ;) {
      const page: Answer<'avatars'> = await this.client.wire.run('avatars', { after });
      for (const one of page.items) if (one.state !== 'off' && one.since !== null) since.set(one.id, one.since);
      if (!page.next) break;
      after = page.next;
    }
    return new Map(users.flatMap(({ user }) => { const at = since.get(user.id); return at === undefined ? [] : [[user.id, at] as const]; }));
  }

  /** Who waits to be let in. */
  async knocking(): Promise<Knocks[]> {
    const access = await this.withAccess();
    // Whoever opened it with the file has a box, and is in no list yet.
    const waits = this.said.holders.filter((one) => isStill(one, access) && (one.gen === null || this.people.users[one.user] !== one.key));
    return waits.map(({ user, key }) => ({ user, key, code: codeOf(key), again: this.people.users[user] !== undefined && this.people.users[user] !== key }));
  }

  async letIn({ user, key }: Pick<Knocks, 'user' | 'key'>): Promise<unknown> {
    const { gen } = this.said;
    const before = this.people.users[user];
    // Whoever had the other key still knows what this one opens, and it may have been
    // somebody else. So they get in together with a new one.
    if (user !== this.me && before !== undefined && before !== key) return this.turn(await this.withAccess(), { user, key });
    const people: People = { ...this.people, users: { ...this.people.users, [user]: key } };
    return this.does('let_in', { user, key, gen, seen: this.said.people, box: await makeBox(key, { vault: this.vault, for: user }, gen, this.key), people: this.list(people) });
  }

  /** Opens for another key of the same person from now on, whom nobody has to let
   * in for that. */
  async becomes(key: string): Promise<void> {
    const { gen } = this.said;
    await this.does('knock', { key, gen, box: await makeBox(key, { vault: this.vault, for: this.me }, gen, this.key) });
  }

  /** Before something is saved: if somebody who has the key has no access any more,
   * there is a new key first. True if there is one now, so look again. */
  async turnIfSomebodyLeft(): Promise<boolean> {
    const access = await this.withAccess();
    // Everybody who was ever given this key: by the list in here, which the server
    // cannot change, and by what it says. A box alone does not tell, because
    // whoever leaves another key has none until they are let in again.
    const had = [...Object.keys(this.people.users), ...this.said.holders.filter((one) => one.had !== null).map((one) => one.user)];
    // Also if somebody else signs in to the same avatar by now, or they have another
    // key and nobody knows yet whether they are the same.
    const isOut = (user: string): boolean => {
      const [now, known] = [this.said.holders.find((one) => one.user === user), this.people.users[user]];
      return !access.has(user) || (now !== undefined && (!isStill(now, access) || (known !== undefined && known !== now.key)));
    };
    const left = had.some((user) => user !== this.me && isOut(user));
    if (left) await this.turn(access);
    return left;
  }

  /** `also` is somebody who is let in with this. */
  private async turn(access: Access, also?: Pick<Holder, 'user' | 'key'>): Promise<void> {
    const [gen, key] = [this.said.gen + 1, newKey()];
    // Only for keys that somebody wrote down in here, and not for what the server
    // says they are.
    const known = this.said.holders.filter((one) => one.user !== also?.user && one.gen !== null && this.people.users[one.user] === one.key && (one.user === this.me || isStill(one, access)));
    const stay: Pick<Holder, 'user' | 'key'>[] = [...known, ...(also ? [also] : [])];
    const boxes = Object.fromEntries(await Promise.all(stay.map(async (one) => [one.user, await makeBox(one.key, { vault: this.vault, for: one.user }, gen, key)] as const)));
    if (!boxes[this.me]) throw new Odd('Your own key is not in the list of this vault. Somebody has to let you in again.');
    const { file } = this.people;
    if (this.said.file && this.said.file.key !== file) throw new Odd('The server says that this vault opens with a file that nobody in here made. Save a new file that opens it, from its menu, and try again.');
    const people: People = { users: Object.fromEntries(stay.map((one) => [one.user, one.key])), file };
    await this.does('turn', {
      gen: this.said.gen, seen: this.said.people, boxes, link: makeLink(this.vault, gen, key, this.key), people: this.list(people, gen, key),
      ...(file && this.said.file && { file_box: await makeBox(file, { vault: this.vault, for: 'file' }, gen, key) }),
    });
  }

  // The file.

  get hasFile(): boolean { return this.said.file !== null; }

  /** A file that opens it, in place of an older one. */
  async makeFile(name: string, day: string): Promise<string | null> {
    const identity = await newIdentity();
    const [key, { gen }] = [await publicOf(identity), this.said];
    const made = await this.does('keep_file', { key, gen, seen: this.said.people, box: await makeBox(key, { vault: this.vault, for: 'file' }, gen, this.key), people: this.list({ ...this.people, file: key }) });
    return made === null ? null : fileText({ name, day, vault: this.vault, key, identity });
  }

  /** Opens it with that file, and gives this person a box of their own. */
  static async withFile({ client, vault, said, identity, does }: { client: Client; vault: string; said: Said; identity: string; does: Does }, text: string): Promise<void> {
    const file = readIdentity(text);
    if (!said.file || said.file.key !== (await publicOf(file))) throw new Unopened('This file opens another vault, or a newer one took its place');
    const { gen, key } = await openBox(file, said.file.box, { vault, for: 'file' });
    if (gen !== said.gen) throw new Odd('The server says that this vault has another key than the one for the file.');
    await remember(client, vault, gen, follow(vault, gen, key, said.links));
    const mine = await publicOf(identity);
    await does('knock', { key: mine, gen, box: await makeBox(mine, { vault, for: client.me }, gen, key) });
  }
}

/** The list of who has a key. It is written anew with every key, or an old one
 * could be put here. Whoever has Write can put anything there, also without a key.
 * Then nobody counts but whoever looks, and the others have to be let in again. */
function peopleIn(keys: Keys, vault: string, { gen, people }: Said, alone: People): People {
  try {
    if (!people.startsWith(`v1.${gen}.`)) return alone;
    const { users, file } = unseal(keys, { vault, id: VAULT, part: 'people' }, people) as { users?: unknown; file?: unknown };
    const known = Object.entries(users as object).filter((one): one is [string, string] => typeof one[1] === 'string');
    return { users: Object.fromEntries(known), file: typeof file === 'string' ? file : undefined };
  } catch {
    return alone;
  }
}

/** A device that has seen a vault knows which key it had. A server that puts
 * another one there cannot say what was before it. */
async function remember(client: Client, vault: string, gen: number, keys: Keys): Promise<void> {
  const place = client.place('vault');
  const seen = (await place.get(`seen ${vault}`)) as { gen: number; name: string } | undefined;
  if (seen) {
    const same = keys.get(seen.gen);
    if (gen < seen.gen) throw new Older('The server gives an older key of this vault than this device has seen.');
    if (!same || nameOf(same) !== seen.name) throw new Older('This is not the key that this vault had when this device last saw it.');
  }
  const key = keys.get(gen);
  if (key) await place.set(`seen ${vault}`, { gen, name: nameOf(key) });
}

/** What a new vault begins with, besides its settings. */
export async function beginning(vault: string, me: string, identity: string): Promise<Record<string, string>> {
  const [key, mine] = [newKey(), await publicOf(identity)];
  const people: People = { users: { [me]: mine } };
  return { key: mine, box: await makeBox(mine, { vault, for: me }, 1, key), people: seal(1, key, { vault, id: VAULT, part: 'people' }, people) };
}

const fileText = ({ name, day, vault, key, identity }: Record<'name' | 'day' | 'vault' | 'key' | 'identity', string>): string => `# This opens the vault "${name.replace(/\s+/g, ' ')}" on node.black, if every other way is lost.
# Whoever has this file, and can reach the vault, can read all of it.
# Keep it where nobody else finds it, and not only on this device.
#
# vault: ${vault}
# made: ${day}
# public key: ${key}
${identity}
`;
