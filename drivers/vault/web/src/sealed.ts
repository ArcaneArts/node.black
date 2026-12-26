// A vault that is encrypted end to end, once somebody can open it: its keys, who
// has them, and changing them when somebody lost access. The server does what it
// is told here and can read none of it. It may also lie, so whatever it says about
// keys is compared with what is written down inside.

import type { Answer, Client, Ref } from '@node-black/client';
import { type Entry, type Hidden, type Seen, split } from './entries.ts';
import { codeOf, follow, type Keys, makeBox, makeLink, nameOf, newIdentity, newKey, openBox, publicOf, readIdentity, seal, unseal, Unopened } from './keys.ts';

/** What the driver says about the keys of a vault. */
export interface Said {
  gen: number;
  people: string;
  me: { key: string; box: string | null; gen: number | null } | null;
  /** Whoever left a public key. Without a generation they wait to be let in. */
  holders: { user: string; key: string; gen: number | null }[];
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

/** Somebody who wants to be let in. */
export interface Knocks {
  user: string;
  key: string;
  code: string;
  /** They were in already, with another key. */
  again: boolean;
}

const VAULT = 'vault';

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
    // Written anew with every key, or an old list could be put here.
    if (!said.people.startsWith(`v1.${gen}.`)) throw new Odd('The list of who has a key is from before the last change of the key.');
    const people = unseal(keys, { vault, id: VAULT, part: 'people' }, said.people) as People;
    return new Sealed({ vault, me, identity, said, keys, people, client, does });
  }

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

  /** Everybody who has access to it now, and is not turned off. */
  private async withAccess(): Promise<ReadonlySet<string>> {
    // Asked now, and never from what this device remembers.
    const { users } = await this.client.wire.run('get_access', { ref: this.vault as Ref });
    const off = new Set<string>();
    for (let after: string | null = null; ;) {
      const page: Answer<'avatars'> = await this.client.wire.run('avatars', { after });
      for (const one of page.items) if (one.state === 'off') off.add(one.id);
      if (!page.next) break;
      after = page.next;
    }
    return new Set(users.map((one) => one.user.id).filter((id) => !off.has(id)));
  }

  /** Who waits to be let in. */
  async knocking(): Promise<Knocks[]> {
    const access = await this.withAccess();
    // Whoever opened it with the file has a box, and is in no list yet.
    const waits = this.said.holders.filter((one) => access.has(one.user) && (one.gen === null || this.people.users[one.user] !== one.key));
    return waits.map(({ user, key }) => ({ user, key, code: codeOf(key), again: this.people.users[user] !== undefined && this.people.users[user] !== key }));
  }

  async letIn({ user, key }: Pick<Knocks, 'user' | 'key'>): Promise<unknown> {
    const { gen } = this.said;
    const people: People = { ...this.people, users: { ...this.people.users, [user]: key } };
    return this.does('let_in', { user, key, gen, box: await makeBox(key, { vault: this.vault, for: user }, gen, this.key), people: this.list(people) });
  }

  /** Before something is saved: if somebody who has the key has no access any more,
   * there is a new key first. True if there is one now, so look again. */
  async turnIfSomebodyLeft(): Promise<boolean> {
    const access = await this.withAccess();
    const left = this.said.holders.some((one) => one.gen !== null && !access.has(one.user));
    if (left) await this.turn(access);
    return left;
  }

  private async turn(access: ReadonlySet<string>): Promise<void> {
    const [gen, key] = [this.said.gen + 1, newKey()];
    // Only for keys that somebody wrote down in here, and not for what the server
    // says they are.
    const stay = this.said.holders.filter((one) => one.gen !== null && this.people.users[one.user] === one.key && (one.user === this.me || access.has(one.user)));
    const boxes = Object.fromEntries(await Promise.all(stay.map(async (one) => [one.user, await makeBox(one.key, { vault: this.vault, for: one.user }, gen, key)] as const)));
    if (!boxes[this.me]) throw new Odd('Your own key is not in the list of this vault. Somebody has to let you in again.');
    const { file } = this.people;
    if (this.said.file && this.said.file.key !== file) throw new Odd('The server says that this vault opens with a file that nobody made.');
    const people: People = { users: Object.fromEntries(stay.map((one) => [one.user, one.key])), file };
    await this.does('turn', {
      gen: this.said.gen, boxes, link: makeLink(this.vault, gen, key, this.key), people: this.list(people, gen, key),
      ...(file && this.said.file && { file_box: await makeBox(file, { vault: this.vault, for: 'file' }, gen, key) }),
    });
  }

  // The file.

  get hasFile(): boolean { return this.said.file !== null; }

  /** A file that opens it, in place of an older one. */
  async makeFile(name: string, day: string): Promise<string | null> {
    const identity = await newIdentity();
    const [key, { gen }] = [await publicOf(identity), this.said];
    const made = await this.does('keep_file', { key, gen, box: await makeBox(key, { vault: this.vault, for: 'file' }, gen, this.key), people: this.list({ ...this.people, file: key }) });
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

/** A device that has seen a vault knows which key it had. A server that puts
 * another one there cannot say what was before it. */
async function remember(client: Client, vault: string, gen: number, keys: Keys): Promise<void> {
  const place = client.place('vault');
  const seen = (await place.get(`seen ${vault}`)) as { gen: number; name: string } | undefined;
  if (seen) {
    const same = keys.get(seen.gen);
    if (gen < seen.gen) throw new Odd('The server gives an older key of this vault than this device has seen.');
    if (!same || nameOf(same) !== seen.name) throw new Odd('This is not the key that this vault had when this device last saw it.');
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
