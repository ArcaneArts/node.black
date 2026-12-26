import type { Entry, Moving, User } from '@node-black/client';
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { load } from './load.ts';

const { refInto, refToRecord } = await load<typeof import('@node-black/client')>('@node-black/client');
const { below, nameTop, readRoute, takePages, toApp, toPath, toRef } = await load<typeof import('../src/route.ts')>('/src/route.ts');
const { isMade } = await load<typeof import('../src/setup.tsx')>('/src/setup.tsx');
const { arriving, changeOf, sorted } = await load<typeof import('../src/tree/rows.ts')>('/src/tree/rows.ts');
const { called, letIn, levelsFor } = await load<typeof import('../src/sharing/words.ts')>('/src/sharing/words.ts');
const { beginningFirst, plainly, refIn } = await load<typeof import('../src/text.tsx')>('/src/text.tsx');
const { linesOf } = await load<typeof import('../src/notices.tsx')>('/src/notices.tsx');
const { toInput } = await load<typeof import('../src/call-acts.tsx')>('/src/call-acts.tsx');

const entry = (name: string, more: Partial<Entry> = {}): Entry => ({
  ref: `node:${name}`, name, kind: 'file', holds_nodes: false, level: 'write', above: [], rev: '1', inside: null, bytes: 1, made: 0, changed: 0, changed_by: null, limited: false, link: null, trashed: null, facts: {}, ...more,
} as Entry);
const folder = (name: string, more: Partial<Entry> = {}) => entry(name, { kind: 'folder', holds_nodes: true, bytes: null, ...more });
const names = (all: readonly Entry[]) => all.map((one) => one.name);

test('any name survives being put in an address and read back', () => {
  for (const path of ['/', '/projects', '/100% sure?', '/a#b/c&d=e', '/ä 😀/x+y', '/..%2F..', '/at/apps/node', '/quote"\'<b>']) {
    const at = readRoute(toPath(path, 'share=node:x'));
    assert.equal(at.is === 'tree' && at.path, path);
    assert.equal(at.query.get('share'), 'node:x');
  }
  for (const ref of ['node:k29x', refInto('k29x', 'main/tide table, 100% "é"?#.md'), refToRecord('k29x', 'event', 'a b/c')]) {
    const at = readRoute(toRef(ref));
    assert.equal(at.is === 'node' && at.ref, ref);
  }
  const app = readRoute(toApp('calendar', 'week/2026-12-21'));
  assert.deepEqual([app.is === 'app' && app.app, app.is === 'app' && app.at], ['calendar', 'week/2026-12-21']);
});

test('a place in something open is known without asking', () => {
  const code = { ref: 'node:code', path: '/projects/code' };
  assert.equal(below('/projects/code/main/src', code), 'main/src');
  assert.equal(below('/projects/code', code), null);
  assert.equal(below('/projects/code 2/main', code), null);
  assert.equal(below(refInto('code', 'main/a b.rs'), code), 'main/a b.rs');
  assert.equal(below(refInto('other', 'main'), code), null);
});

test('an address that somebody typed wrong does not stop the app', () => {
  const at = readRoute('/at/%E0%A4%A/x');
  assert.equal(at.is === 'tree' && at.path, '/%E0%A4%A/x');
  assert.equal(readRoute('/settings/x').is, 'page');
  assert.equal(readRoute('').is, 'tree');
});

test('an address begins with the name of the organization', () => {
  const read = (address: string) => { const at = readRoute(address); return at.is === 'tree' ? [at.path, at.or] : at.is; };
  try {
    nameTop('Tidewater Boats & Söhne');
    assert.equal(toPath('/launch/a b.md'), '/tidewater-boats-s%C3%B6hne/launch/a%20b.md');
    for (const top of ['/tidewater-boats-s%C3%B6hne', '/at']) assert.deepEqual([read(`${top}/launch/a%20b.md`), read(top)], [['/launch/a b.md', undefined], ['/', undefined]], top);
    // As somebody types it, or from when the organization had another name.
    assert.deepEqual(read('/company/harbor.png'), ['/company/harbor.png', '/harbor.png']);
    // A folder may be called what a page is called.
    assert.deepEqual(read(toPath('/apps/notices')), ['/apps/notices', undefined]);
    // An organization may too, and is none the worse for it.
    for (const name of ['Apps', 'v1', 'MCP', '…', '']) {
      nameTop(name);
      assert.equal(toPath('/x'), '/at/x', name);
    }
    nameTop('Connect');
    assert.equal(toPath('/x'), '/connect/x');
    takePages(['connect']);
    assert.equal(read('/connect'), 'page');
    nameTop('');
    nameTop('Connect');
    assert.equal(toPath('/x'), '/at/x');
  } finally {
    nameTop('');
  }
});

test('folders come first, numbers count, and what is closed is last either way', () => {
  const all = [entry('file 10'), folder('b'), entry('closed', { level: null }), entry('file 2'), folder('a')];
  assert.deepEqual(names(sorted(all, { by: 'name', down: false })), ['a', 'b', 'file 2', 'file 10', 'closed']);
  assert.deepEqual(names(sorted(all, { by: 'name', down: true })), ['b', 'a', 'file 10', 'file 2', 'closed']);
  const sizes = [entry('small', { bytes: 1 }), entry('closed', { level: null, bytes: 9 }), entry('large', { bytes: 5 })];
  assert.deepEqual(names(sorted(sizes, { by: 'bytes', down: true })), ['large', 'small', 'closed']);
});

test('a file on its way is a row in its folder only, and says what it waits for', () => {
  const moving = { request: 'r1', op: 'create', input: { in: 'node:api', name: 'tide.txt' }, bytes: 2000, at: 5, waiting: false, progress: 0.5 } as unknown as Moving;
  const sam = { id: 'sam', name: 'Sam' } as User;
  assert.deepEqual(arriving([moving], folder('boathouse'), sam), []);
  const [row] = arriving([moving], folder('api'), sam);
  assert.equal(row?.node.name, 'tide.txt');
  assert.equal(row?.live?.progress, 0.5);
  assert.equal(arriving([{ ...moving, waiting: true }], folder('api'), sam)[0]?.live?.text, 'Waiting to send');
  // A folder is only a name, so there is nothing to say about it.
  const made = arriving([{ ...moving, input: { in: 'node:api', name: 'art', kind: 'folder' }, bytes: undefined }], folder('api'), sam)[0];
  assert.deepEqual([made?.node.kind, made?.node.holds_nodes, made?.live, made && isMade(made.node)], ['folder', true, undefined, false]);
});

test('sharing with an avatar names whoever could not get in without it', () => {
  const user = (id: string) => ({ id, name: id.toUpperCase() });
  const has = { user: user('claude'), connects: [user('dana'), user('lee')], level: 'read', owner: false, here: null, above: null } as Parameters<typeof letIn>[0];
  assert.deepEqual(letIn(has, new Set(['dana'])), ['LEE']);
  assert.deepEqual(levelsFor(folder('api'), (level) => (level === 'read' ? 'Has Write from projects' : undefined)).map((one) => one.not), ['Has Write from projects', undefined, undefined]);
  assert.equal(called(folder('x'.repeat(200))), 'this folder');
});

test('a field nobody filled in is not sent, and zero and no are', () => {
  assert.deepEqual(toInput({ title: 'Regatta', where: '', at: null, seats: 0, whole_day: false, note: undefined }), { title: 'Regatta', seats: 0, whole_day: false });
});

test('a notice says who did what, and then where, when and in which words', () => {
  type One = Parameters<typeof linesOf>[0];
  const from = (name: string, text: string, values: object = {}, more: object = {}) => ({ times: 1, name, who: { user: { id: 'sam', name: 'Sam' }, through: null, really: null }, said: { id: 'x', text, values, holds: {}, who: null }, ...more }) as unknown as One;
  /** As the screen does it: the values in their places. */
  const said: Parameters<typeof linesOf>[1] = (one) => one.text.replace(/\{(\w+)\}/g, (_, name: string) => (name === 'who' ? 'Sam' : String(one.values[name])));
  const lines = (one: One) => linesOf(one, said, '9:59 pm');
  assert.deepEqual(lines(from('chat', 'mentioned you: {text}', { text: 'Can you, [@Lee](node:lee)?' })), { name: 'Sam mentioned you', note: 'chat · 9:59 pm · "Can you, @Lee?"' });
  assert.deepEqual(lines(from('launch.md', 'commented', { text: 'Down is easy.' })), { name: 'Sam commented', note: 'launch.md · 9:59 pm · "Down is easy."' });
  // The sentence begins with who it was, so the name is not said twice.
  assert.deepEqual(lines(from('boathouse', '{who} asks you to review {title}', { who: 'sam', title: 'Low tide' })), { name: 'Sam asks you to review Low tide', note: 'boathouse · 9:59 pm' });
  // A letter that an AI sends says which one it is.
  assert.deepEqual(lines(from('support', '{by} sends {subject} later, unless you stop it', { by: "Claude Code on Sam's laptop", subject: 'Re: Mud' })), { name: "Claude Code on Sam's laptop sends Re: Mud later, unless you stop it", note: 'support · 9:59 pm' });
  // It speaks to whoever reads it. The name is of who wrote the message.
  assert.deepEqual(lines(from('lunch', 'You wanted to come back to this: {text}', { text: 'Soup is ready' })), { name: 'You wanted to come back to this', note: 'lunch · Sam · 9:59 pm · "Soup is ready"' });
  // It begins with the thing, so who it was stands below.
  assert.deepEqual(lines(from('bugs', '{title} is yours now', { title: 'Times are cut off' })), { name: 'Times are cut off is yours now', note: 'bugs · Sam · 9:59 pm' });
  assert.deepEqual(lines(from('answers.md', 'shared {name} with you', { name: 'answers.md' }, { times: 3 })), { name: 'Sam shared answers.md with you, 3 times', note: '9:59 pm' });
  // A message from one person to another.
  assert.deepEqual(lines(from('Sam', '{text}', { text: 'Good. Then I do not have to read along' })), { name: 'Sam wrote to you', note: '9:59 pm · "Good. Then I do not have to read along"' });
  // Nobody did it.
  assert.deepEqual(lines(from('tasks', '{text}', { text: 'Due yesterday: A page' }, { who: null })), { name: 'Due yesterday: A page', note: 'tasks · 9:59 pm' });
});

test('whoever is called what somebody types comes before those with it in the middle', () => {
  const named = (...all: string[]) => all.map((name) => ({ name }));
  assert.deepEqual(beginningFirst(named('Rosa Blum', 'Sam', 'Lee Sander'), 'Sa').map((one) => one.name), ['Sam', 'Lee Sander', 'Rosa Blum']);
});

test('Markdown becomes plain words, wherever it is cut off', () => {
  assert.equal(plainly('# Launch\n\nWe **open** on the `14th`.\n- ask [Lee](node:lee)\n1. row'), 'Launch We open on the 14th. ask Lee row');
  assert.equal(plainly('see [the plan](node:k2'), 'see the plan');
  assert.equal(plainly('row [2] of 3'), 'row [2] of 3');
});

test('a row says who changed it, also if nobody did', () => {
  const ago = () => 'just now';
  const by = (user: { id: string; name: string } | null) => entry('users', { changed: 5, changed_by: { user, through: null, really: null } as Entry['changed_by'] });
  assert.equal(changeOf(by({ id: 'sam', name: 'Sam' }), ago), 'Sam, just now');
  assert.equal(changeOf(by(null), ago), 'node.black, just now');
  assert.equal(changeOf(entry('closed', { changed: null }), ago), '');
  // Who it was on another server, nobody knows, and of a folder there not even when.
  const away = { looked: null, waiting: false, trouble: null, mark: null, no_way_back: false };
  assert.equal(changeOf({ ...by(null), away }, ago), 'just now');
  assert.equal(changeOf({ ...by(null), away, holds_nodes: true }, ago), '');
});

test('an address of ours leads to a thing, and any other does not', () => {
  const at = (path: string) => refIn(`https://boats.example.org${path}`, 'https://boats.example.org');
  assert.deepEqual(
    ['/node/k29x', '/node/k29x%23message/a1', '/node/k29x/src/main.rs', '/at/projects/launch%20brief.md?comment=c1', '/apps/notes/k29x?new', '/apps/chat?open=node%3Ak29x%23message%2Fa1', '/apps/calendar', '/at', '/notices'].map(at),
    ['node:k29x', 'node:k29x#message/a1', 'node:k29x/src/main.rs', '/projects/launch brief.md', 'node:k29x', 'node:k29x#message/a1', null, null, null],
  );
  assert.equal(refIn('https://elsewhere.example.org/node/k29x', 'https://boats.example.org'), null);
  assert.equal(refIn('node:k29x', ''), null);
});
