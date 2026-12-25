// The browser's wire against the real server. `crates/nbk-cli/tests/client.rs`
// runs this, with the path of the program in NBK.

import assert from 'node:assert/strict';
import { type ChildProcess, spawn } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { after, afterEach, beforeEach, test } from 'node:test';
import type { Event, Input } from '../src/generated.ts';
import { httpWire } from '../src/http.ts';
import { signIn } from '../src/sign-in.ts';
import { shows } from './authenticator.ts';
import { Problem, Unreachable, type Wire } from '../src/wire.ts';

let folder = '';
const folders: string[] = [];
let running: ChildProcess | undefined;
beforeEach(() => folders.push((folder = mkdtempSync(join(tmpdir(), 'nbk-client-')))));
afterEach(kill);
after(() => folders.forEach((one) => rmSync(one, { recursive: true, force: true })));

/** Ends it like a power cut would. */
async function kill() {
  const ended = running && running.exitCode === null && running.signalCode === null && new Promise((done) => running?.once('exit', done));
  running?.kill('SIGKILL');
  await ended;
}

async function until(what: string, done: () => boolean) {
  for (let n = 0; n < 400 && !done(); n++) await new Promise((later) => setTimeout(later, 25));
  assert.ok(done(), what);
}

/** Starts it, and gives the first line that it says with this in it. */
async function start(listen: string, wanted: RegExp): Promise<string> {
  const nbk = spawn(process.env.NBK ?? 'nbk', ['serve', '--listen', listen, '--folder', folder, '--person', 'Sam'], { stdio: ['ignore', 'pipe', 'inherit'] });
  running = nbk;
  for await (const line of createInterface(nbk.stdout)) {
    const found = wanted.exec(line);
    if (found) return found[0];
  }
  throw new Error('nbk ended before it said anything');
}

/** A browser on one of the server's own pages, as far as the server can tell. */
function browser(origin: string): { fetch: typeof fetch; socket: (address: string) => WebSocket } {
  const cookies = new Map<string, string>();
  const cookie = () => [...cookies].map(([name, value]) => `${name}=${value}`).join('; ');
  const ask: typeof fetch = async (to, init) => {
    const headers = new Headers(init?.headers);
    headers.set('origin', origin);
    headers.set('cookie', cookie());
    const got = await fetch(to, { ...init, headers });
    for (const cookie of got.headers.getSetCookie()) {
      const [, name = '', value = ''] = /^([^=]+)=([^;]*)/.exec(cookie) ?? [];
      if (/max-age=0;/i.test(cookie)) cookies.delete(name);
      else cookies.set(name, value);
    }
    return got;
  };
  // Node takes headers here, which a browser adds by itself.
  const socket = (address: string) => new WebSocket(address, { headers: { origin, cookie: cookie() } } as never);
  return { fetch: ask, socket };
}

/** Uses an invitation with an authenticator app. */
async function comeIn(door: ReturnType<typeof signIn>, code: string) {
  const { id, secret } = await door.newAuthenticator(code);
  const { user, codes = [] } = await door.addAuthenticator(id, shows(secret), code);
  return { user, codes, secret };
}

test('a browser signs in, works, loses the server and finds it again', async () => {
  const link = new URL(await start('127.0.0.1:0', /http:\S+\/invite\/\S+/));
  const { origin: base } = link;
  const { fetch, socket } = browser(base);
  const door = signIn({ base, fetch });
  const wire = httpWire({ base, fetch, socket });
  await assert.rejects(wire.run('me', {}), (e) => e instanceof Problem && e.wrong.error === 'signed_out');

  const code = link.pathname.replace('/invite/', '');
  assert.equal((await door.about()).new, true);
  const invited = await door.invitation(code);
  assert.deepEqual([invited.user.name, invited.first], ['Sam', true]);
  const { codes, secret } = await comeIn(door, code);
  assert.equal(codes.length, 10);
  assert.equal((await door.about()).new, undefined);
  assert.equal((await wire.run('me', {})).user.handle, 'sam');
  const ways = await door.ways();
  assert.deepEqual([ways.passkeys, ways.codes, typeof ways.authenticator?.made], [[], 10, 'number']);

  const plan = await wire.run('create', { in: '/', name: 'plan.md' }, { bytes: new Blob(['# Plan']) });
  const { ref } = plan.entry;
  assert.deepEqual(await wire.run('read', { ref }).then(({ name, text }) => [name, text]), ['plan.md', '# Plan']);
  await assert.rejects(wire.run('create', { in: '/', name: 'PLAN.md' }), (e) => e instanceof Problem && e.wrong.error === 'taken' && e.wrong.name === 'plan.md');

  // Large enough to be sent in parts.
  const film = Buffer.from(Uint8Array.from({ length: 9_000_000 }, (_, n) => (n * 13) % 251));
  let parts = 0;
  const made = await wire.run('create', { in: '/', name: 'film.mp4' }, { bytes: new Blob([film]), onProgress: () => (parts += 1) });
  assert.ok(parts > 2, `${parts}`);
  const back = await fetch(wire.address({ ref: made.entry.ref }));
  assert.ok(Buffer.from(await back.arrayBuffer()).equals(film));

  // Another browser changes something, and this one hears of it.
  const heard: Event[] = [];
  const stop = wire.watch({ on: [], after: null }, (event) => heard.push(event));
  await new Promise((later) => setTimeout(later, 400));
  assert.equal(heard.length, 0, 'nothing has happened');
  const other = browser(base);
  // This one is let in by the first, which shows once more who is there.
  const beside = signIn({ base, ...other });
  const asked = await beside.ask();
  const waits = beside.answer(asked, new AbortController().signal);
  assert.equal((await door.asked(asked.code)).near, true);
  await door.prove({ digits: shows(secret, 30_000) });
  await door.say(asked.code, true);
  await waits;
  const second = httpWire({ base, ...other });
  const written = performance.now();
  await second.run('write', { ref, text: '# Better' });
  await until('it hears of the change', () => heard.some((one) => one.type === 'changed' && one.it.ref === ref));
  console.log(`heard after ${Math.round(performance.now() - written)} ms, counted from before it was written`);

  // And who is there, while somebody looks at the same thing.
  const here: string[][] = [];
  const leave = wire.watch({ on: [ref] }, (event) => event.type === 'here' && here.push(event.who.map((one) => one.screen)));
  await new Promise((later) => setTimeout(later, 300));
  await second.run('arrive', { ref, screen: 'the other one' });
  await until('it hears who came', () => here.at(-1)?.includes('the other one') === true);
  leave();

  await kill();
  await assert.rejects(wire.run('get', { ref }), Unreachable);
  assert.equal(wire.online.get(), false);
  await start(`127.0.0.1:${link.port}`, /node.black is at/);
  await until('it is back by itself', () => wire.online.get());
  assert.equal((await wire.run('read', { ref })).text, '# Better');
  await until('it hears that it may have missed something', () => heard.at(-1)?.type === 'behind');
  stop();

  await door.signOut();
  await assert.rejects(wire.run('me', {}), (e) => e instanceof Problem && e.wrong.error === 'signed_out');
});

/** An editor, as far as the server can tell. */
function editor(wire: Wire, ref: Input<'get'>['ref'], client: string) {
  type Tell = { type: string; version: number; updates: { by: string }[]; can_write: boolean };
  const told: Tell[] = [];
  let version = 0;
  const line = wire.text?.({ ref }, {
    open: () => line?.send(JSON.stringify({ client })),
    message(text) {
      const tell = JSON.parse(text) as Tell;
      told.push(tell);
      if (tell.type === 'welcome') version = tell.version;
      if (tell.type === 'updates') version = tell.version + tell.updates.length;
    },
    close: () => told.push({ type: 'gone', version, updates: [], can_write: false }),
  });
  assert.ok(line);
  return {
    told,
    has: (what: string, times = 1) => until(`${client} hears ${what}`, () => told.filter(({ type }) => type === what).length >= times),
    /** Adds something at the end of a text of this length. */
    add: (length: number, text: string) => line.send(JSON.stringify({ type: 'push', version, changes: [[length, [0, text]]] })),
    close: () => line.close(),
  };
}

test('Sam and an AI on the same account write in one text, and the power goes', async () => {
  const link = new URL(await start('127.0.0.1:0', /http:\S+\/invite\/\S+/));
  const { origin: base } = link;
  const sam = browser(base);
  await comeIn(signIn({ base, ...sam }), link.pathname.replace('/invite/', ''));
  const wire = httpWire({ base, ...sam });
  const { ref } = (await wire.run('create', { in: '/', name: 'plan.md' }, { bytes: new Blob(['# Plan']) })).entry;
  const { key, connection } = await wire.run('connect', { name: 'Claude', kind: 'ai', level: 'write' });
  const authorization = `Bearer ${key}`;
  const ai = httpWire({
    base,
    fetch: (to, init) => fetch(to, { ...init, headers: { ...init?.headers, authorization } }),
    socket: (address) => new WebSocket(address, { headers: { authorization } } as never),
  });

  const mine = editor(wire, ref, 'mine');
  await mine.has('welcome');
  const its = editor(ai, ref, 'its');
  await its.has('welcome');
  // Each of them types before the server has saved what the other one typed.
  mine.add(6, ' of Sam');
  await its.has('updates');
  its.add(13, ', read by Claude');
  await mine.has('updates', 2);
  mine.add(29, ', and by Sam');
  await its.has('updates', 3);
  // What it said is safe, it said so. Now the power goes.
  await kill();
  await mine.has('gone');

  await start(`127.0.0.1:${link.port}`, /node.black is at/);
  const text = '# Plan of Sam, read by Claude, and by Sam';
  assert.equal((await wire.run('read', { ref })).text, text);
  const who = async () => {
    const { items } = await wire.run('history', { ref });
    return items.filter(({ rev }) => rev !== null).map(({ who }) => [who.user?.name, who.through?.name]).reverse();
  };
  assert.deepEqual(await who(), [['Sam', undefined], ['Sam', undefined], ['Sam', 'Claude'], ['Sam', undefined]]);

  // Cut off right after it typed something. That is still its own.
  const again = editor(ai, ref, 'its');
  await again.has('welcome');
  again.add(text.length, ' (checked)');
  await again.has('updates');
  await wire.run('set_connection', { id: connection.id, on: false });
  await again.has('gone');
  assert.equal((await wire.run('read', { ref })).text, `${text} (checked)`);
  assert.deepEqual((await who()).at(-1), ['Sam', 'Claude']);
});
