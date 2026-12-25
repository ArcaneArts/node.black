// The browser's wire, against a server that does whatever a test wants.
// `against-nbk.ts` tries it on the real one.

import assert from 'node:assert/strict';
import { createServer, type IncomingMessage, type ServerResponse } from 'node:http';
import type { AddressInfo } from 'node:net';
import { test, type TestContext } from 'node:test';
import { httpWire, query } from '../src/http.ts';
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

test('watching says something only when something happened', async (t) => {
  let happened = 7;
  let access = false;
  const { asked, base } = await serve(t, (one, to) => {
    const { after = happened, limit = 50 } = JSON.parse(String(one.body)) as { after?: number; limit?: number };
    const last = Math.min(happened, after + limit);
    json(to, 200, { items: Array.from({ length: last - after }, (_, n) => ({ change: after + n + 1 })), entries: [], last, more: last < happened, access });
  });
  const heard: string[] = [];
  const stop = httpWire({ base, every: 20 }).watch({ on: [], after: null }, (event) => heard.push(event.type));
  const calm = () => new Promise((later) => setTimeout(later, 150));
  await calm();
  assert.deepEqual(heard, []);
  happened = 9;
  await calm();
  assert.deepEqual(heard, ['behind']);
  // More than fits in one answer is one thing to hear.
  happened = 900;
  await calm();
  assert.equal(heard.length, 2);
  // What they may open can change without anything having happened.
  access = true;
  await calm();
  access = false;
  assert.ok(heard.length > 2);
  stop();
  await calm();
  const before = [heard.length, asked.length];
  happened = 901;
  await calm();
  assert.deepEqual([heard.length, asked.length], before);
});

test('too many tries say how long to wait', async (t) => {
  const { asked, base } = await serve(t, (_, to) => json(to, 429, { error: 'refused', why: 'too many tries. Wait 8 seconds and try again', message: 'x' }));
  await assert.rejects(signIn({ base }).password('sam', 'x'), (e) => e instanceof Problem && e.message === 'Too many tries. Wait 8 seconds and try again');
  assert.deepEqual([asked[0]?.path, JSON.parse(String(asked[0]?.body))], ['/auth/password', { user: 'sam', password: 'x' }]);
});
