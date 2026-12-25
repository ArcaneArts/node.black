// The browser's wire, against a server that does whatever a test wants.
// `against-nbk.ts` tries it on the real one.

import assert from 'node:assert/strict';
import { createServer, type IncomingMessage, type ServerResponse } from 'node:http';
import type { AddressInfo } from 'node:net';
import { test, type TestContext } from 'node:test';
import { httpWire, query, zoneHere } from '../src/http.ts';
import type { Socket } from '../src/line.ts';
import { signIn } from '../src/sign-in.ts';
import { Problem, Unreachable } from '../src/wire.ts';

interface Asked {
  method: string;
  path: string;
  body: Buffer;
  headers: IncomingMessage['headers'];
}
type Answer = (asked: Asked, answer: ServerResponse) => void;

async function serve(t: TestContext, answer: Answer) {
  const asked: Asked[] = [];
  const server = createServer(async (from, to) => {
    const parts: Buffer[] = [];
    for await (const part of from) parts.push(part as Buffer);
    const one = { method: from.method ?? '', path: from.url ?? '', body: Buffer.concat(parts), headers: from.headers };
    asked.push(one);
    answer(one, to);
  });
  await new Promise<void>((ready) => server.listen(0, '127.0.0.1', ready));
  t.after(() => (server.closeAllConnections(), server.close()));
  return { asked, server, base: `http://127.0.0.1:${(server.address() as AddressInfo).port}` };
}
const json = (to: ServerResponse, status: number, body: unknown) => to.writeHead(status, { 'content-type': 'application/json' }).end(JSON.stringify(body));

test('input goes in the body, and next to contents in the address', async (t) => {
  const { asked, base } = await serve(t, (_, to) => json(to, 200, {}));
  const wire = httpWire({ base, actAs: 'dana' });
  await wire.run('list', { ref: '/a b', limit: 5, after: undefined }, { request: 'r1' });
  assert.deepEqual([asked[0]?.method, asked[0]?.path, JSON.parse(String(asked[0]?.body))], ['POST', '/v1/list', { ref: '/a b', limit: 5, act_as: 'dana', request: 'r1' }]);
  await wire.run('create', { in: '/', name: 'ä&b.md', input: { a: 1 } }, { bytes: new Blob(['hi']) });
  const { pathname, searchParams } = new URL(asked[1]?.path ?? '', base);
  assert.deepEqual([pathname, Object.fromEntries(searchParams), String(asked[1]?.body)], ['/v1/create', { in: '/', name: 'ä&b.md', input: '{"a":1}', act_as: 'dana' }, 'hi']);
  assert.equal(wire.address({ ref: 'node:k29x', rev: 3 }, { download: true }), `${base}/v1/read?ref=node%3Ak29x&rev=3&act_as=dana&download=true`);
  assert.equal(query({ ids: ['a', 'b'], on: true, no: null }), 'ids=a&ids=b&on=true');
});

test('a no is a problem, and silence is something else', async (t) => {
  let answer: Answer = (_, to) => json(to, 403, { error: 'no_access', needs: 'write', message: 'no' });
  const { base, server } = await serve(t, (one, to) => answer(one, to));
  const wire = httpWire({ base });
  const heard: boolean[] = [];
  wire.online.subscribe(() => heard.push(wire.online.get()));
  const fails = async (check: (e: unknown) => boolean) => assert.rejects(wire.run('get', { ref: '/' }), check);
  await fails((e) => e instanceof Problem && e.wrong.error === 'no_access' && e.message === 'This needs Write' && !e.prove);
  answer = (_, to) => json(to, 403, { error: 'refused', why: 'show that it is you', message: 'x', prove: true });
  await fails((e) => e instanceof Problem && e.prove);
  answer = (_, to) => json(to, 403, { error: 'prove', message: 'x' });
  await fails((e) => e instanceof Problem && e.prove && e.wrong.error === 'prove');
  answer = (_, to) => to.writeHead(500).end('<h1>oh no</h1>');
  await fails((e) => e instanceof Problem && e.wrong.error === 'broken');
  assert.deepEqual(heard, [], 'a no is an answer');
  // A proxy that is up, in front of a server that is not.
  answer = (_, to) => to.writeHead(502).end('<h1>Bad gateway</h1>');
  await fails((e) => e instanceof Unreachable);
  answer = (_, to) => json(to, 200, {});
  await wire.run('get', { ref: '/' });
  server.closeAllConnections();
  server.close();
  await fails((e) => e instanceof Unreachable);
  assert.deepEqual(heard, [false, true, false]);
  const given = new AbortController();
  given.abort();
  await assert.rejects(wire.run('get', { ref: '/' }, { signal: given.signal }), { name: 'AbortError' });
});

/** Keeps what arrives, as the real one does. */
function keeper(breaks: (at: number) => 'before' | 'after' | undefined) {
  let kept = Buffer.alloc(0);
  let gone = false;
  const answer: Answer = (one, to) => {
    if (one.method === 'POST') return void to.writeHead(201, { location: '/uploads/u1' }).end();
    if (one.method === 'DELETE') return void ((gone = true), to.writeHead(204).end());
    if (one.method === 'HEAD') return void to.writeHead(204, { 'upload-offset': String(kept.length) }).end();
    const how = breaks(kept.length);
    if (how === 'before') return void to.destroy();
    if (Number(one.headers['upload-offset']) !== kept.length) return void to.writeHead(409, { 'upload-offset': String(kept.length) }).end();
    kept = Buffer.concat([kept, one.body]);
    if (how === 'after') return void to.destroy();
    if (one.headers['upload-complete'] === '?1') return json(to, 200, { id: 'hash', bytes: kept.length });
    to.writeHead(204, { 'upload-offset': String(kept.length) }).end();
  };
  return { answer, kept: () => kept, gone: () => gone };
}
const film = Buffer.from(Uint8Array.from({ length: 11_000_000 }, (_, n) => (n * 7) % 251));

test('a large upload goes on after a break, wherever it broke', async (t) => {
  const broken = new Set<string>();
  const once = (name: 'before' | 'after') => (broken.has(name) ? undefined : (broken.add(name), name));
  // Once before anything arrived, and once when only the answer got lost.
  const { answer, kept, gone } = keeper((at) => (at === 0 ? once('before') : once('after')));
  const { base } = await serve(t, answer);
  const seen: number[] = [];
  const got = await httpWire({ base }).run('upload', {}, { bytes: new Blob([film]), onProgress: (sent) => seen.push(sent) });
  assert.deepEqual(got, { id: 'hash', bytes: film.length });
  assert.ok(kept().equals(film), 'the same bytes');
  assert.deepEqual([...broken], ['before', 'after']);
  assert.deepEqual(seen, [...seen].sort((a, b) => a - b));
  assert.equal(seen.at(-1), film.length);
  assert.equal(gone(), false);
});

test('an upload that somebody stops is thrown away', async (t) => {
  const { answer, gone } = keeper(() => undefined);
  const { base } = await serve(t, answer);
  const stop = new AbortController();
  const all = httpWire({ base }).run('upload', {}, { bytes: new Blob([film]), signal: stop.signal, onProgress: (sent) => sent > 0 && stop.abort() });
  await assert.rejects(all, { name: 'AbortError' });
  for (let n = 0; n < 100 && !gone(); n++) await new Promise((later) => setTimeout(later, 10));
  assert.ok(gone());
});

/** A lasting connection in the hands of a test. */
class Played implements Socket {
  readyState: Socket['readyState'] = 0;
  onopen: Socket['onopen'] = null;
  onmessage: Socket['onmessage'] = null;
  onclose: Socket['onclose'] = null;
  sent: { id: number; op?: string; stop?: boolean; act_as?: string }[] = [];
  send(text: unknown) {
    this.sent.push(JSON.parse(String(text)));
  }
  open() {
    this.readyState = 1;
    this.onopen?.call(this as never, new Event('open'));
  }
  say(what: object) {
    this.onmessage?.call(this as never, new MessageEvent('message', { data: JSON.stringify(what) }));
  }
  close(code = 1006) {
    if (this.readyState === 3) return;
    this.readyState = 3;
    this.onclose?.call(this as never, Object.assign(new Event('close'), { code }) as CloseEvent);
  }
}
const until = async (what: string, done: () => boolean) => {
  for (let n = 0; n < 400 && !done(); n++) await new Promise((later) => setTimeout(later, 10));
  assert.ok(done(), what);
};

test('everybody who watches shares one connection, and hears once of a break', async (t) => {
  const { base } = await serve(t, (_, to) => json(to, 200, {}));
  const lines: Played[] = [];
  const socket = () => (lines.push(new Played()), lines.at(-1) as Played);
  const wire = httpWire({ base, socket, actAs: 'dana' });
  const all: string[] = [];
  const one: string[] = [];
  const stopAll = wire.watch({ on: [] }, (event) => all.push(event.type));
  t.after(stopAll);
  const stopOne = wire.watch({ on: ['node:k29x'] }, (event) => one.push(event.type));
  t.after(stopOne);
  const [first] = lines as [Played];
  first.open();
  assert.deepEqual(first.sent.map(({ id, op, act_as }) => [id, op, act_as]), [[1, 'watch', 'dana'], [2, 'watch', 'dana']]);
  first.say({ id: 1, ok: {} });
  first.say({ id: 2, ok: {} });
  first.say({ id: 1, event: { type: 'changed' } });
  first.say({ id: 2, event: { type: 'here' } });
  assert.deepEqual([all, one], [['changed'], ['here']], 'nobody is behind at the start');

  first.close();
  await until('it comes back', () => lines.length === 2);
  const second = lines[1] as Played;
  second.open();
  // Not before the server listens, or something could happen in between.
  assert.equal(all.length, 1);
  second.say({ id: 1, ok: {} });
  assert.deepEqual([all, one], [['changed', 'behind'], ['here']]);

  stopOne();
  assert.deepEqual(second.sent.at(-1), { id: 2, stop: true });
  second.say({ id: 2, event: { type: 'here' } });
  assert.deepEqual(one, ['here']);
  stopAll();
  assert.equal(second.readyState, 3, 'nobody needs it any more');
  await new Promise((later) => setTimeout(later, 700));
  assert.equal(lines.length, 2, 'and it stays that way');
});

test('a server that is gone for a while is found again', async (t) => {
  let up = false;
  const { base } = await serve(t, (_, to) => (up ? json(to, 200, {}) : to.writeHead(502).end()));
  const lines: Played[] = [];
  const socket = () => {
    const line = new Played();
    lines.push(line);
    setTimeout(() => (up ? line.open() : line.close()), 1);
    return line;
  };
  const wire = httpWire({ base, socket });
  const stop = wire.watch({ on: [] }, () => {});
  t.after(stop);
  // Longer than it takes to give up on the connection itself.
  await until('it tries', () => lines.length >= 4);
  assert.equal(wire.online.get(), false);
  up = true;
  // It hears by an ordinary request that the server is back, a little earlier.
  await until('it is back over the lasting connection, not by asking', () => lines.at(-1)?.readyState === 1);
  assert.equal(wire.online.get(), true);
  stop();
});

test('a request that failed once does not leave it offline, while the lasting connection lives on', async (t) => {
  let up = true;
  const { asked, base } = await serve(t, (_, to) => (up ? json(to, 200, {}) : to.writeHead(502).end()));
  const line = new Played();
  const wire = httpWire({ base, socket: () => line });
  const stop = wire.watch({ on: [] }, () => {});
  line.open();
  assert.equal(wire.online.get(), true);
  up = false;
  await assert.rejects(wire.run('me', {}), Unreachable);
  assert.equal(wire.online.get(), false);
  // Nobody asks for anything more, and nothing is said over the connection.
  await until('it keeps asking', () => asked.length >= 3);
  assert.equal(wire.online.get(), false);
  up = true;
  await until('it is back', () => wire.online.get());
  assert.equal(line.readyState, 1);
  stop();
  const before = asked.length;
  await new Promise((later) => setTimeout(later, 700));
  assert.equal(asked.length, before, 'and then it leaves the server alone');
});

test('whoever is cut off hears so at once, and not when they press something', async (t) => {
  const { base } = await serve(t, (_, to) => json(to, 401, { error: 'signed_out', message: 'signed out' }));
  const lines: Played[] = [];
  const heard: string[] = [];
  const stop = httpWire({ base, socket: () => (lines.push(new Played()), lines.at(-1) as Played) }).watch({ on: [] }, (event) => heard.push(event.type));
  t.after(stop);
  const [line] = lines as [Played];
  line.open();
  line.say({ id: 1, ok: {} });
  line.close(4403);
  assert.deepEqual(heard, ['behind']);
});

test('where no lasting connection gets through, it asks', async (t) => {
  let happened = 7;
  let access = false;
  const { asked, base } = await serve(t, (one, to) => {
    const { after = happened, limit = 50 } = JSON.parse(String(one.body)) as { after?: number; limit?: number };
    const last = Math.min(happened, after + limit);
    json(to, 200, { items: Array.from({ length: last - after }, (_, n) => ({ change: after + n + 1 })), entries: [], last, more: last < happened, access });
  });
  // A proxy that does not know what this is, in front of a server that works.
  const refused = () => {
    const line = new Played();
    setTimeout(() => line.close(), 1);
    return line;
  };
  const heard: string[] = [];
  const stop = httpWire({ base, socket: refused, every: 20 }).watch({ on: [], after: null }, (event) => heard.push(event.type));
  t.after(stop);
  /** Until it has asked a few times more, so whatever happened before is heard. */
  const looked = async () => {
    const times = () => asked.filter((one) => one.path === '/v1/changes').length;
    const from = times();
    await until('it asks again', () => times() >= from + 4);
  };
  await until('it gives up on it', () => asked.some((one) => one.path === '/v1/changes'));
  await looked();
  assert.deepEqual(heard.splice(0), ['behind'], 'for what happened while it tried');
  happened = 9;
  await looked();
  assert.deepEqual(heard, ['behind']);
  // More than fits in one answer is one thing to hear.
  happened = 900;
  await looked();
  assert.equal(heard.length, 2);
  // What they may open can change without anything having happened.
  access = true;
  await looked();
  access = false;
  assert.ok(heard.length > 2);
  stop();
  const calm = () => new Promise((later) => setTimeout(later, 150));
  await calm();
  const before = [heard.length, asked.length];
  happened = 901;
  await calm();
  assert.deepEqual([heard.length, asked.length], before);
});

test('too many tries say how long to wait', async (t) => {
  const { asked, base } = await serve(t, (_, to) => json(to, 429, { error: 'refused', why: 'too many tries. Wait 8 seconds and try again', message: 'x' }));
  await assert.rejects(signIn({ base }).authenticator('sam', '123456'), (e) => e instanceof Problem && e.message === 'Too many tries. Wait 8 seconds and try again');
  assert.deepEqual([asked[0]?.path, JSON.parse(String(asked[0]?.body))], ['/auth/authenticator', { user: 'sam', digits: '123456' }]);
});

test('every call says the time zone of the device, and the lasting connection once', async (t) => {
  const here = Intl.DateTimeFormat().resolvedOptions().timeZone;
  assert.equal(zoneHere(), here);
  const { base, asked } = await serve(t, (_, to) => json(to, 200, {}));
  let address = '';
  const wire = httpWire({ base, socket: (at) => { address = at; return new Played(); } });
  await wire.run('me', {});
  await wire.run('create', { in: '/', name: 'a.md' }, { bytes: new Blob(['hi']) });
  const stop = wire.watch({ on: [], after: null }, () => {});
  stop();
  assert.equal(asked.length, 2);
  for (const one of asked) assert.equal(one.headers['nbk-zone'], here, one.path);
  assert.equal(new URL(address).searchParams.get('zone'), here);
});
