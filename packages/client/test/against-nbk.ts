// The browser's wire against the real server. `crates/nbk-cli/tests/client.rs`
// runs this, with the path of the program in NBK.

import assert from 'node:assert/strict';
import { type ChildProcess, spawn } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { after, test } from 'node:test';
import type { Event } from '../src/generated.ts';
import { httpWire } from '../src/http.ts';
import { signIn } from '../src/sign-in.ts';
import { Problem, Unreachable } from '../src/wire.ts';

const folder = mkdtempSync(join(tmpdir(), 'nbk-client-'));
let running: ChildProcess | undefined;
after(() => (running?.kill('SIGKILL'), rmSync(folder, { recursive: true, force: true })));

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

test('a browser signs in, works, loses the server and finds it again', async () => {
  const link = new URL(await start('127.0.0.1:0', /http:\S+\/invite\/\S+/));
  const { origin: base } = link;
  const { fetch, socket } = browser(base);
  const door = signIn({ base, fetch });
  const wire = httpWire({ base, fetch, socket });
  await assert.rejects(wire.run('me', {}), (e) => e instanceof Problem && e.wrong.error === 'signed_out');

  const code = link.pathname.replace('/invite/', '');
  assert.equal((await door.invitation(code)).user.name, 'Sam');
  await door.accept(code, 'a long sentence');
  assert.equal((await wire.run('me', {})).user.handle, 'sam');
  assert.deepEqual(await door.ways(), { password: true, passkeys: [] });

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
  const until = async (what: string, done: () => boolean) => {
    for (let n = 0; n < 400 && !done(); n++) await new Promise((later) => setTimeout(later, 25));
    assert.ok(done(), what);
  };
  await new Promise((later) => setTimeout(later, 400));
  assert.equal(heard.length, 0, 'nothing has happened');
  const other = browser(base);
  await signIn({ base, ...other }).password('sam', 'a long sentence');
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

  const ended = new Promise((done) => running?.once('exit', done));
  running?.kill('SIGKILL');
  await ended;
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
