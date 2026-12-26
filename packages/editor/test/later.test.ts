// What a closed page left behind gets to the server by itself.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { ChangeSet, Text } from '@codemirror/state';
import { alone, type Keep } from '../src/live/alone.ts';
import { sendLeft } from '../src/live/later.ts';
import type { LiveOptions } from '../src/live/live.ts';
import type { Ask, Join, Tell } from '../src/live/say.ts';

Object.assign(globalThis, { addEventListener: () => {}, removeEventListener: () => {} });
// Node has no locks. One page at a time is all this needs.
Object.defineProperty(navigator, 'locks', { value: { request: async (_: string, __: object, does: (lock: object) => unknown) => does({}) }, configurable: true });

const PAGE = 'node:page';
/** A device on which somebody added a word to "one" and closed the page. */
function device(): { keep: Keep; kept: Map<string, unknown> } {
  const change = ChangeSet.of({ from: 3, insert: ' two' }, 3).toJSON();
  const kept = new Map<string, unknown>([[PAGE, JSON.stringify({ client: 'a', knownAs: 'sam/a', session: 's', version: 4, known: 'one', mine: [{ change, sent: false }], confirmed: 0 })]]);
  return { kept, keep: { get: async (key) => kept.get(key), set: async (key, value) => void kept.set(key, value), remove: async (key) => void kept.delete(key) } };
}

/** A server with one text. */
function server(more: { text?: string; can_write?: boolean; closed?: 'gone' | 'large' | 'stopped' } = {}) {
  const has = { text: more.text ?? 'one', open: 0 };
  const connect: LiveOptions['connect'] = (hears) => {
    has.open += 1;
    let version = 4;
    const say = (tell: Tell) => queueMicrotask(() => hears.message(JSON.stringify(tell)));
    queueMicrotask(hears.open);
    return {
      send: (words) => {
        const ask = JSON.parse(words) as Join | Ask;
        if (!('type' in ask)) {
          if (more.closed) return say({ type: 'closed', why: more.closed });
          const same = more.text === undefined;
          version = same ? 4 : 9;
          return say({ type: 'welcome', client: 'sam/a', session: same ? 's' : 't', version, revision: 1, text: same ? null : has.text, updates: [], here: [], can_write: more.can_write ?? true, accepted: 0 });
        }
        if (ask.type !== 'push') return;
        const updates = ask.changes.map((change) => ({ client: 'sam/a', by: 'sam', change }));
        for (const { change } of updates) has.text = ChangeSet.fromJSON(change).apply(Text.of(has.text.split('\n'))).toString();
        say({ type: 'updates', version, updates });
        version += updates.length;
      },
      close: () => { has.open -= 1; queueMicrotask(hears.close); },
    };
  };
  return { has, connect };
}

test('it is sent without anybody opening the page, and forgotten here', async () => {
  const { keep, kept } = device();
  const { has, connect } = server();
  assert.deepEqual(await sendLeft(keep, PAGE, connect), { how: 'sent' });
  assert.equal(has.text, 'one two');
  await new Promise((done) => setTimeout(done, 5));
  assert.equal(kept.size, 0);
  assert.equal(has.open, 0);
  assert.deepEqual(await sendLeft(keep, PAGE, connect), { how: 'nothing' });
});

test('it goes to the right place in a text that others changed for a week', async () => {
  const { keep } = device();
  const { has, connect } = server({ text: 'a week later\none' });
  assert.deepEqual(await sendLeft(keep, PAGE, connect), { how: 'sent' });
  assert.equal(has.text, 'a week later\none two');
});

test('without an answer it stays', async () => {
  const { keep, kept } = device();
  const none: LiveOptions['connect'] = (hears) => { queueMicrotask(hears.close); return { send: () => {}, close: () => {} }; };
  assert.deepEqual(await sendLeft(keep, PAGE, none), { how: 'waits' });
  assert.deepEqual(await sendLeft(keep, PAGE, () => ({ send: () => {}, close: () => {} }), 20), { how: 'waits' });
  assert.deepEqual(await sendLeft(keep, PAGE, server({ closed: 'stopped' }).connect, 60), { how: 'waits' });
  assert.equal(kept.size, 1);
  const { has, connect } = server();
  assert.deepEqual(await sendLeft(keep, PAGE, connect), { how: 'sent' });
  assert.equal(has.text, 'one two');
});

test('what the server does not take is given back whole, and kept until it is somewhere', async () => {
  for (const no of [{ closed: 'gone' as const }, { closed: 'large' as const }, { can_write: false }, null]) {
    const { keep, kept } = device();
    const { has, connect } = server(no ?? {});
    const left = await sendLeft(keep, PAGE, no && connect);
    assert.ok(left.how === 'refused', JSON.stringify(left));
    assert.equal(left.text, 'one two');
    assert.equal(has.text, 'one');
    assert.equal(kept.size, 1);
    await left.forget();
    assert.equal(kept.size, 0);
  }
});

/** Locks as a browser has them: whoever comes second gets none. */
function withLocks(does: () => Promise<void>): Promise<void> {
  const taken = new Set<string>();
  const before = Object.getOwnPropertyDescriptor(navigator, 'locks')!;
  const request = async (name: string, _: object, uses: (lock: object | null) => unknown) => {
    if (taken.has(name)) return uses(null);
    taken.add(name);
    try { return await uses({}); } finally { taken.delete(name); }
  };
  Object.defineProperty(navigator, 'locks', { value: { request }, configurable: true });
  return does().finally(() => Object.defineProperty(navigator, 'locks', before));
}

test('whoever opens the page meanwhile gets the words, and a place to keep more', () => withLocks(async () => {
  // A server that is there and never answers, such as for a file on another one that is gone.
  const silent: LiveOptions['connect'] = (hears) => { queueMicrotask(hears.open); return { send: () => {}, close: () => {} }; };
  for (const wait of [0, 5]) {
    const { keep, kept } = device();
    const sending = sendLeft(keep, PAGE, silent, 60_000);
    await new Promise((done) => setTimeout(done, wait));
    const page = alone(keep, PAGE, true);
    const words = await page.read();
    assert.match(words ?? 'nothing', / two/);
    assert.deepEqual(await sending, { how: 'waits' });
    await page.write('more');
    assert.equal(kept.get(PAGE), 'more');
    page.close();
    // And once the page is closed they go out.
    kept.set(PAGE, device().kept.get(PAGE));
    const { has, connect } = server();
    assert.deepEqual(await sendLeft(keep, PAGE, connect), { how: 'sent' });
    assert.equal(has.text, 'one two');
  }
}));
