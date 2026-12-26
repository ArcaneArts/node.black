// Several people with one encrypted vault: who gets which key, whatever somebody
// does right before they lose access, and whoever is faster.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { Client } from '@node-black/client';
import { newIdentity, publicOf, Unopened, unseal } from '../src/keys.ts';
import { beginning, type Does, Older, type Said, Sealed } from '../src/sealed.ts';

const VAULT = 'node:k29x';
interface Holder { user: string; key: string; box: string | null; gen: number | null; at: number }

/** The driver, as far as it is about keys: `src/sealed.rs`. */
class Server {
  gen = 1;
  people = '';
  holders = new Map<string, Holder>();
  links: { gen: number; link: string }[] = [];
  file: { key: string; box: string } | null = null;
  access = new Set<string>();
  now = 1;
  /** Since when it is the same person who signs in, and nothing if nobody does. */
  since = new Map<string, number | null>();

  said(user: string): Said {
    const own = this.holders.get(user);
    return structuredClone({
      gen: this.gen, people: this.people, links: this.links, file: this.file,
      me: own ? { key: own.key, box: own.box, gen: own.gen } : null,
      holders: [...this.holders.values()].map((one) => ({ user: one.user, key: one.key, gen: one.box ? one.gen : null, had: one.gen, at: one.at })),
    });
  }
  does = (user: string): Does => async (action, input) => {
    const { key, box, people, link, boxes, file_box: fileBox } = input as Record<string, string> & { boxes: Record<string, string> };
    const conflict = (what: string): never => { throw new Error(`conflict: ${what}`); };
    if (action !== 'knock' && input.gen !== this.gen) conflict('the key of this vault');
    if (['let_in', 'keep_file', 'turn'].includes(action) && input.seen !== this.people) conflict('who has a key');
    const there = this.holders.get(user);
    switch (action) {
      case 'knock': this.holders.set(user, { user, key: key!, box: box ?? null, gen: box ? this.gen : there?.gen ?? null, at: this.now }); break;
      case 'let_in': this.holders.set(String(input.user), { user: String(input.user), key: key!, box: box!, gen: this.gen, at: this.holders.get(String(input.user))?.at ?? this.now }); this.people = people!; break;
      case 'keep_file': this.file = { key: key!, box: box! }; this.people = people!; break;
      case 'turn':
        this.gen += 1;
        for (const one of this.holders.values()) if (boxes[one.user]) Object.assign(one, { box: boxes[one.user], gen: this.gen }); else this.holders.delete(one.user);
        this.links.push({ gen: this.gen, link: link! });
        this.people = people!;
        if (this.file) this.file.box = fileBox!;
        break;
      default: throw new Error(action);
    }
    return {};
  };
}

class Person {
  readonly kept = new Map<string, unknown>();
  readonly client: Client;
  readonly server: Server;
  readonly name: string;
  identity = '';
  constructor(server: Server, name: string) {
    this.server = server;
    this.name = name;
    this.client = {
      me: name,
      wire: { run: async (op: string) => (op === 'get_access' ? { users: [...server.access].map((id) => ({ user: { id } })) } : { items: [...server.access].map((id) => ({ id, state: 'on', since: server.since.has(id) ? server.since.get(id) : 0 })), next: null }) },
      place: () => ({ get: async (key: string) => this.kept.get(key), set: async (key: string, value: unknown) => void this.kept.set(key, value), remove: async (key: string) => void this.kept.delete(key), keys: async () => [...this.kept.keys()] }),
    } as unknown as Client;
  }
  open = (): Promise<Sealed | null> => Sealed.open(this.client, VAULT, this.server.said(this.name), this.identity, this.server.does(this.name));
  async must(): Promise<Sealed> { const sealed = await this.open(); assert.ok(sealed, `${this.name} is not let in`); return sealed; }
}

async function world(...names: string[]): Promise<{ server: Server; people: Person[] }> {
  const server = new Server();
  const people = await Promise.all(['sam', ...names].map(async (name) => { const one = new Person(server, name); one.identity = await newIdentity(); server.access.add(name); return one; }));
  const [sam, ...others] = people as [Person, ...Person[]];
  const start = await beginning(VAULT, 'sam', sam.identity);
  server.people = start.people!;
  server.holders.set('sam', { user: 'sam', key: start.key!, box: start.box!, gen: 1, at: 0 });
  for (const one of others) {
    assert.equal(await one.open(), null);
    await (await sam.must()).letIn({ user: one.name, key: await publicOf(one.identity) });
    await one.must();
  }
  return { server, people };
}
/** What somebody writes next, and whether a key from before opens it. */
async function opens(writer: Person, before: Sealed): Promise<boolean> {
  await (await writer.must()).turnIfSomebodyLeft();
  const { entries: [entry] } = (await writer.must()).sealed([{ id: 'entry1', entry: { sort: 'login', title: 'Harbor', password: 'new one' } }]) as { entries: { show: string }[] };
  try {
    unseal(before.keys, { vault: VAULT, id: 'entry1', part: 'show' }, entry!.show);
    return true;
  } catch (e) {
    assert.ok(e instanceof Unopened);
    return false;
  }
}

test('somebody who lost access is shut out of what comes next', async () => {
  const { server, people: [sam, lee] } = await world('lee');
  const before = await lee!.must();
  assert.equal(await opens(sam!, before), true);
  server.access.delete('lee');
  assert.equal(await opens(sam!, before), false);
});

test('also if they left another key before that, and so had no box any more', async () => {
  const { server, people: [sam, lee] } = await world('lee');
  const before = await lee!.must();
  await server.does('lee')('knock', { key: await publicOf(await newIdentity()) });
  server.access.delete('lee');
  assert.equal(await opens(sam!, before), false);
});

test('also if somebody else signs in to their avatar, before that one was ever here', async () => {
  const { server, people: [sam, lee] } = await world('lee');
  const theirs = await lee!.must();
  server.now = 5;
  server.since.set('lee', 5);
  assert.equal(await opens(sam!, theirs), false);
  assert.deepEqual(Object.keys(server.holders.get('lee') ?? {}), [], 'the one before has no box any more');
});

test('and if nobody signs in to it any more', async () => {
  const { server, people: [sam, lee] } = await world('lee');
  const theirs = await lee!.must();
  server.since.set('lee', null);
  assert.equal(await opens(sam!, theirs), false);
});

test('whoever comes to an avatar after somebody is let in with a new key', async () => {
  const { server, people: [sam, lee] } = await world('lee');
  const before = await lee!.must();
  server.now = 5;
  server.since.set('lee', 5);
  const next = new Person(server, 'lee');
  next.identity = await newIdentity();
  assert.equal(await next.open(), null, 'the new one is in without being let in');
  const [knock] = await (await sam!.must()).knocking();
  assert.deepEqual([knock?.user, knock?.key, knock?.again], ['lee', await publicOf(next.identity), true]);
  await (await sam!.must()).letIn(knock!);
  assert.equal((await next.must()).said.gen, 2);
  assert.equal(await opens(sam!, before), false, 'the one before reads what comes next');
  assert.deepEqual(await (await sam!.must()).knocking(), []);
});

test('also if letting them in was taken back', async () => {
  const { server, people: [sam] } = await world();
  const before = structuredClone({ people: server.people });
  const lee = new Person(server, 'lee');
  lee.identity = await newIdentity();
  server.access.add('lee');
  await lee.open();
  await (await sam!.must()).letIn({ user: 'lee', key: await publicOf(lee.identity) });
  const theirs = await lee.must();
  // What undo does: the box and the list go, and that they had one stays.
  Object.assign(server.holders.get('lee')!, { box: null });
  server.people = before.people;
  server.access.delete('lee');
  assert.equal(await opens(sam!, theirs), false);
});

test('two who let somebody in at the same moment do not undo each other', async () => {
  const { server, people: [sam, dana] } = await world('dana');
  const waits = [];
  for (const name of ['lee', 'mika']) {
    const one = new Person(server, name);
    one.identity = await newIdentity();
    server.access.add(name);
    await one.open();
    waits.push(one);
  }
  const [ofSam, ofDana] = [await sam!.must(), await dana!.must()];
  await ofSam.letIn({ user: 'lee', key: await publicOf(waits[0]!.identity) });
  const second = { user: 'mika', key: await publicOf(waits[1]!.identity) };
  // Dana's list is from before, and would take Lee out again.
  await assert.rejects(ofDana.letIn(second), /conflict: who has a key/);
  await (await dana!.must()).letIn(second);
  assert.deepEqual(await (await sam!.must()).knocking(), []);
});

test('a file that is made while somebody is let in stays a way in', async () => {
  const { server, people: [sam, dana, lee] } = await world('dana', 'lee');
  const old = await dana!.must();
  const file = await (await sam!.must()).makeFile('Crown', 'today');
  const mika = { user: 'mika', key: await publicOf(await newIdentity()) };
  await assert.rejects(old.letIn(mika), /conflict: who has a key/);
  // Somebody leaves, and the next key goes to the file as well.
  const before = await lee!.must();
  server.access.delete('lee');
  assert.equal(await opens(sam!, before), false);
  const nora = new Person(server, 'nora');
  nora.identity = await newIdentity();
  await Sealed.withFile({ client: nora.client, vault: VAULT, said: server.said('nora'), identity: nora.identity, does: server.does('nora') }, file!);
  assert.equal((await nora.must()).said.gen, 2);
});

test('a list of people that says nothing does not close the vault', async () => {
  // Whoever has Write can put anything there, also without a key.
  const { server, people: [sam, lee] } = await world('lee');
  const before = await lee!.must();
  server.people = 'v1.1.AAAA';
  const sealed = await sam!.must();
  // Nobody is taken at the word of the server: only Sam gets the next key.
  assert.deepEqual((await sealed.knocking()).map((one) => one.user), ['lee']);
  server.access.delete('lee');
  assert.equal(await opens(sam!, before), false);
  assert.deepEqual([...server.holders.keys()], ['sam']);
});

test('after the server came back from a backup, somebody has to say so', async () => {
  const { server, people: [sam, lee] } = await world('lee');
  const backup = structuredClone({ gen: server.gen, people: server.people, holders: server.holders, links: server.links });
  const before = await lee!.must();
  server.access.delete('lee');
  assert.equal(await opens(sam!, before), false);
  Object.assign(server, backup);
  // It could just as well be a server that wants the old key back.
  await assert.rejects(sam!.must(), Older);
  await Sealed.believe(sam!.client, VAULT);
  assert.equal((await sam!.must()).said.gen, 1);
});

test('whoever began again and still has the key before needs nobody to let them in', async () => {
  const { server, people: [sam] } = await world();
  const old = await sam!.must();
  sam!.identity = await newIdentity();
  const mine = await publicOf(sam!.identity);
  await old.becomes(mine);
  const now = await sam!.must();
  // The list inside has the old key until they write the new one down.
  await now.letIn({ user: 'sam', key: mine });
  assert.deepEqual(await (await sam!.must()).knocking(), []);
  assert.equal(server.holders.get('sam')?.key, mine);
});
