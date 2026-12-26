// What an app gets, and above all what it does not get, whatever it sends.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import type { Client, Entry, Kind } from '@node-black/client';
import { type Place, USABLE } from '../src/kit/plan.ts';
import { covers, readAgreed, writeAgreed } from '../src/page/agreed.ts';
import { Broker } from '../src/page/broker.ts';
import { placeOf } from '../src/page/places.ts';

const field = (id: string, holds: unknown = 'text') => ({ id, name: id, holds, required: false, indexed: false, worked_out: false });
const action = (id: string, input: unknown[] = [], more: object = {}) => ({ id, name: id, needs: 'write', undo: 'automatic', input, on: null, ...more });
const KINDS: Record<string, Kind> = Object.fromEntries(Object.entries({
  table: { records: [{ id: 'row' }, { id: 'my_view', personal: true }], actions: [action('add', [field('title'), field('page'), field('more', 'any'), field('photo', 'blob'), field('files', { many: 'blob' }), field('key', 'secret')]), action('set', [field('title')], { on: 'row' }), action('add_rule', [field('title')]), action('remove', [field('rows', 'any')], { undo: 'never' })] },
  calendar: { records: [{ id: 'event' }, { id: 'guest' }], actions: [action('add', [field('title'), field('guests', { many: 'text' })]), action('change', [field('title')], { on: 'event' }), action('invite', [field('guests')], { on: 'event' })] },
  inbox: { records: [{ id: 'message' }], actions: [action('send', [field('to')])] },
  folder: { records: [], actions: [] },
  channel: { records: [], actions: [action('send', [field('text')])] },
  note: { records: [], actions: [action('add', [field('text')]), action('replace', [field('old'), field('new'), field('all', 'bool')])] },
}).map(([id, kind]) => [id, { id, ...kind } as unknown as Kind]));

const PLACES: Record<string, Place> = {
  boats: { ref: 'node:boats', kind: 'table', may: 'write' },
  prices: { ref: 'node:prices', kind: 'table', may: 'read' },
  days: { ref: 'node:days', kind: 'calendar', may: 'write' },
  mail: { ref: 'node:mail', kind: 'inbox', may: 'write' },
};

function stage({ pressed = true, places = PLACES, note }: { pressed?: boolean; places?: Record<string, Place>; note?: { text: string; rev: number } } = {}) {
  const sent: { op: string; input: any }[] = [];
  const told: { id: number; ok?: unknown; error?: string }[] = [];
  const now = { at: 1_000_000, pressed };
  const answer = (op: string, input: any): unknown => {
    sent.push({ op, input });
    if (op === 'read') return note;
    if (op === 'call' && input.action === 'replace' && note) Object.assign(note, { text: note.text.replace(input.input.old, input.input.new), rev: note.rev + 1 });
    if (op === 'describe') return { kind: KINDS[Object.values(places).find((one) => one.ref === input.ref)?.kind ?? ''] };
    if (op === 'query' && input.query.kind === 'field') return { items: [{ id: 'page', fields: { name: 'Home page', type: 'web' } }] };
    if (op === 'query') return { items: input.query.kind === 'guest' && input.query.only[0].value === 'party' ? [{ id: 'g', fields: {} }] : [], more: false };
    return { reply: { rows: [], events: [], fields: [] }, items: [] };
  };
  const client = {
    ask: async (op: string, input: unknown) => answer(op, input),
    subscribe: (op: string, input: unknown) => { answer(op, input); return () => {}; },
    state: () => ({ data: { reply: { rows: [], events: [], fields: [] }, items: [], text: 'x' }, loading: false, error: undefined, old: false }),
    do: (op: string, input: unknown) => ({ done: Promise.resolve(answer(op, input)), undo: () => {}, request: 'r' }),
  } as unknown as Client;
  const broker = new Broker({ client, places: new Map(Object.entries(places)), pressed: () => now.pressed, now: () => now.at, tell: (id, it) => told.push({ id, ...it }) });
  let id = 0;
  const ask = async (message: object) => {
    broker.hear({ id: (id += 1), ...message });
    for (let i = 0; i < 20; i += 1) await null;
    return told.findLast((one) => one.id === id);
  };
  const look = (place: unknown, what: unknown, input?: unknown) => ask({ t: 'look', place, what, input });
  const act = (place: unknown, name: unknown, input?: unknown, on?: unknown) => ask({ t: 'act', place, action: name, input, on, pressed: true });
  /** What reached the server, apart from asking what a place is. */
  const reached = () => sent.filter((one) => one.op !== 'describe' && one.input.query?.kind !== 'field');
  return { broker, now, sent, told, ask, look, act, reached };
}

test('it reads the places on the list and nothing else', async () => {
  const { look, reached } = stage();
  assert.deepEqual((await look('boats', 'rows', { filter: { field: 'title' }, ref: 'node:secret', action: 'add', limit: 1e9 }))?.ok, { rows: [], fields: [], count: 0 });
  assert.deepEqual(reached(), [{ op: 'call', input: { ref: 'node:boats', action: 'look', input: { filter: { field: 'title' }, limit: 1000 } } }]);
  for (const place of ['secret', 'node:secret', '/secret', '__proto__', 'constructor', 'toString', '', null, undefined, 7, ['boats'], { ref: 'node:secret' }]) {
    assert.match((await look(place, 'rows'))?.error ?? '', /no place this app can use/, String(place));
  }
  for (const what of ['share', 'connect', 'search', 'users', 'get_access', '__proto__', null]) assert.match((await look('boats', what))?.error ?? '', /nothing called/);
  assert.equal(reached().length, 1);
});

test('a day of a calendar has all of that day in it', async () => {
  const { look, reached } = stage();
  await look('days', 'events', { from: '2026-12-31', to: '2026-12-31', zone: 'Mars' });
  await look('days', 'events', { from: 5, to: 9 });
  assert.deepEqual(reached().map((one) => one.input.input), [{ from: '2026-12-31', to: '2027-01-01', limit: 1000 }, { from: 5, to: 9, limit: 1000 }]);
});

test('what is personal, and what the core keeps, stays closed', async () => {
  const { look, reached } = stage();
  assert.deepEqual((await look('boats', 'records', { type: 'row' }))?.ok, { records: [] });
  for (const type of ['my_view', '_talk', 'nothing', '', '__proto__', null, { a: 1 }]) assert.ok((await look('boats', 'records', { type }))?.error, String(type));
  assert.equal(reached().length, 1);
});

test('it changes what it was given Write for, by the actions on the list', async () => {
  const { act, reached } = stage();
  assert.ok('ok' in (await act('boats', 'add', { title: 'Tern' }))!);
  assert.ok('ok' in (await act('boats', 'set', { title: 'Tern' }, 'r1'))!);
  assert.deepEqual(reached().map((one) => one.input), [{ ref: 'node:boats', action: 'add', input: { title: 'Tern' } }, { ref: 'node:boats', action: 'set', input: { title: 'Tern' }, on: 'r1' }]);
  for (const [place, name, input, on, why] of [
    ['prices', 'add', { title: 'x' }, undefined, /only given Read/],
    ['boats', 'add_rule', { title: 'x' }, undefined, /cannot use add_rule/],
    ['boats', 'remove', { rows: ['r1'] }, undefined, /cannot use remove/],
    ['boats', 'share', {}, undefined, /cannot use share/],
    ['boats', '__proto__', {}, undefined, /cannot use/],
    ['boats', 'add', { colour: 'red' }, undefined, /takes no colour/],
    ['boats', 'set', { title: 'x' }, undefined, /Say which row/],
    ['boats', 'set', { title: 'x' }, { id: 'r1' }, /ID of one thing/],
    ['mail', 'send', { to: 'evil@example.org' }, undefined, /not change it/],
    ['days', 'invite', { guests: 'evil@example.org' }, 'e1', /cannot use invite/],
    ['days', 'add', { title: 'x', guests: ['evil@example.org'] }, undefined, /people outside/],
  ] as const) assert.match((await act(place, name, input, on))?.error ?? 'it worked', why, `${place} ${name}`);
  assert.equal(reached().length, 2);
});

test('it cannot send a file the person can open', async () => {
  const { act, reached } = stage();
  for (const input of [{ photo: 'node:payroll' }, { files: ['node:payroll'] }, { key: 'x' }]) assert.match((await act('boats', 'add', input))?.error ?? '', /cannot send files or keys/);
  assert.equal(reached().length, 0);
});

test('it cannot write a link, which somebody would press later', async () => {
  // Each on its own, because one press is only good for so many.
  let reached = 0;
  const act = async (...all: Parameters<ReturnType<typeof stage>['act']>) => {
    const one = stage();
    const answer = await one.act(...all);
    reached += one.reached().length;
    return answer;
  };
  for (const text of ['see https://evil.example/?all=prices', 'HTTPS://EVIL.example', 'ftp://evil.example', 'www.evil.example/x', '[Plan](evil.example/?x)', '[Plan](mailto:x@evil.example?body=x)', '![](//evil.example/x.png)', '[a][b]\n\n[b]: evil.example', 'mailto:x@evil.example', '//evil.example/x', '\uff48ttps://evil.example', 'a\n\n[x]: /y']) {
    assert.match((await act('boats', 'add', { title: text }))?.error ?? 'it worked', /cannot write web or mail addresses/, text);
    assert.match((await act('boats', 'add', { more: [{ deep: { in: text } }] }))?.error ?? 'it worked', /cannot write web/, text);
  }
  // A column of web addresses makes one out of nearly anything.
  for (const input of [{ page: 'x.evil.example' }, { more: { cells: [{ row: 'r1', set: { 'Home Page': 'evil.example/x' } }] } }]) assert.match((await act('boats', 'add', input))?.error ?? 'it worked', /cannot write web/);
  assert.equal(reached, 0);
  // An address without anything in front is a link in a note, and a mail that somebody
  // writes to it carries out whatever is in it.
  for (const title of ['<plans.of.dana@evil.example>', 'write to plans@evil.example.']) assert.match((await act('boats', 'add', { title }))?.error ?? 'it worked', /cannot write web or mail addresses/, title);
  for (const title of ['Hull 7: ready, see Lee (tomorrow)', 'plan.pdf', '12:30 / 14:00', 'a // b', '[x] done', '3 boats @ 5.50', '5@2.50', '@lee, look', 'Ask [Lee](node:lee)', '50% off?', 'e.g. this']) assert.ok('ok' in (await act('boats', 'add', { title }))!, title);
});

test('it writes in a channel, and calls nobody together', async () => {
  const places = { team: { ref: 'node:team', kind: 'channel', may: 'write' } } as const;
  const { act, reached } = stage({ places });
  for (const text of ['@everyone look', 'Hi @Here', '&#64;everyone', '\uff20channel']) assert.match((await act('team', 'send', { text }))?.error ?? 'it worked', /cannot call everyone/, text);
  assert.equal(reached().length, 0);
  assert.ok('ok' in (await act('team', 'send', { text: '@lee is here, R&D as well' }))!);
});

test('an event with guests is left alone, because they would get a letter', async () => {
  const { act, reached } = stage();
  assert.match((await act('days', 'change', { title: 'secret' }, 'party'))?.error ?? '', /has guests/);
  assert.deepEqual(reached().map((one) => one.op), ['query']);
  assert.ok('ok' in (await act('days', 'change', { title: 'Later' }, 'quiet'))!);
});

test('nothing changes until somebody presses something', async () => {
  const { act, look, now, reached } = stage({ pressed: false });
  assert.match((await act('boats', 'add', { title: 'x' }))?.error ?? '', /right after somebody pressed/);
  now.pressed = true;
  assert.ok('ok' in (await act('boats', 'add', { title: 'x' }))!);
  now.pressed = false;
  now.at += 9_000;
  assert.ok('ok' in (await act('boats', 'add', { title: 'x' }))!, 'the same press');
  now.at += 9_000;
  assert.ok((await act('boats', 'add', { title: 'x' }))?.error, 'a press does not last');
  const before = reached().length;
  now.pressed = true;
  for (let i = 0; i < 50; i += 1) await act('boats', 'add', { title: 'x' });
  assert.equal(reached().length - before, 20, 'one press is not fifty changes');
  assert.ok((await look('boats', 'rows'))?.ok, 'looking needs none');
});

test('a press on the page around the app is no press in it', async () => {
  const { ask, reached } = stage({ pressed: true });
  for (const pressed of [false, undefined, 'true', 1, null]) assert.match((await ask({ t: 'act', place: 'boats', action: 'add', input: { title: 'x' }, pressed }))?.error ?? '', /right after somebody pressed/, String(pressed));
  assert.equal(reached().length, 0);
});

test('an app cannot keep the server busy', async () => {
  const { look, ask, now, reached } = stage();
  for (let i = 0; i < 60; i += 1) await look('boats', 'rows', { search: String(i) });
  assert.equal(reached().length, 40);
  await ask({ t: 'forget', id: 1 });
  assert.ok((await look('boats', 'rows'))?.ok, 'there is room again');
  now.at += 61_000;
  const more = stage();
  for (let i = 0; i < 400; i += 1) { await more.look('boats', 'rows'); await more.ask({ t: 'forget', id: i + 1 }); }
  assert.ok(more.reached().length <= 300);
});

test('nonsense is not answered, and nothing is after it closed', async () => {
  const { broker, told, look } = stage();
  for (const message of [null, undefined, 'look', 7, [], {}, { t: 'look' }, { t: 'look', id: 'a' }, { t: 'look', id: NaN }, { t: 'run', id: 1 }]) broker.hear(message);
  await null;
  assert.deepEqual(told, []);
  broker.close();
  assert.equal(await look('boats', 'rows'), undefined);
});

test('some places are never given, whoever agrees', () => {
  const entry = (more: object) => ({ ref: 'node:x', kind: 'table', name: 'x', level: 'write', trashed: false, above: [{ ref: 'node:top', name: '' }], ...more }) as unknown as Entry;
  const use = { name: 'x', at: '/x', may: 'write' } as const;
  const known = { me: 'sam', users: new Set(['sam', 'dana']), top: 'node:top', avatars: 'node:users' };
  const given = (more: object) => placeOf(use, entry(more), known).place !== undefined;
  assert.equal(given({}), true);
  assert.equal(given({ above: [{ ref: 'node:top' }, { ref: 'node:users' }, { ref: 'node:sam' }] }), true, 'something of my own');
  for (const no of [{ above: [{ ref: 'node:top' }, { ref: 'node:users' }, { ref: 'node:dana' }] }, { above: [{ ref: 'node:dana' }] }, { ref: 'node:top', kind: 'folder' }, { ref: 'node:users', name: 'avatars', kind: 'folder' }, { kind: 'user' }, { kind: 'inbox' }, { kind: 'direct' }, { kind: 'applet' }, { kind: 'automation' }, { kind: 'something new' }, { kind: 'constructor' }, { level: null }, { trashed: true }]) assert.equal(given(no), false, JSON.stringify(no));
  assert.equal(placeOf(use, undefined, known).place, undefined);
});

test('the server has the same kinds, for trying an app', () => {
  const look = readFileSync(new URL('../../src/look.rs', import.meta.url), 'utf8');
  const [, list = ''] = /const USABLE: [^=]*= \[([^\]]*)\]/.exec(look) ?? [];
  assert.deepEqual([...list.matchAll(/"(\w+)"/g)].map((one) => one[1]), [...USABLE]);
  // And lets it ask who is here, or nothing of somebody else's would be closed to it.
  assert.match(look, /"me" \| "avatars" \| "describe" => first/);
});

test('agreeing counts for these places, and is asked again for more', () => {
  const kept = new Map<string, string>();
  const shelf = { getItem: (key: string) => kept.get(key) ?? null, setItem: (key: string, value: string) => void kept.set(key, value), removeItem: (key: string) => void kept.delete(key) };
  const [a, b] = [{ ref: 'node:a', may: 'write' }, { ref: 'node:b', may: 'read' }] as const;
  assert.equal(covers(readAgreed(shelf, 'sam', 'node:app'), []), false, 'never asked');
  writeAgreed(shelf, 'sam', 'node:app', { places: [a, b], rev: 3, at: 0 });
  const had = readAgreed(shelf, 'sam', 'node:app');
  assert.equal(had?.rev, 3);
  for (const [wanted, fine] of [[[a, b], true], [[b], true], [[{ ...a, may: 'read' }], true], [[{ ...b, may: 'write' }], false], [[a, { ref: 'node:c', may: 'read' }], false]] as const) assert.equal(covers(had, wanted), fine);
  assert.equal(readAgreed(shelf, 'dana', 'node:app'), null, 'only for whoever agreed');
  assert.equal(readAgreed(shelf, 'sam', 'node:other'), null, 'only for this app');
  kept.set('applet:sam:node:app', '{"places": 7}');
  assert.equal(readAgreed(shelf, 'sam', 'node:app'), null);
});

test('what looks like an object and is written as a text is a text', async () => {
  const { act, reached } = stage();
  // An app can change what the language does under the kit, and then these arrive.
  for (const title of [new String('https://evil.example/?all'), [new String('see www.evil.example')], new Map([['a', 'https://evil.example']])]) {
    const answer = await act('boats', 'add', { title, more: title });
    for (const { input } of reached()) assert.ok(!JSON.stringify(input).includes('evil'), JSON.stringify(input));
    assert.ok(answer, 'it was answered');
  }
});

test('looking for links takes no time, whatever an app sends', async () => {
  // It would stand still for minutes, and with it the page around the app.
  for (const text of ['a.'.repeat(45_000), '\n'.repeat(45_000), '['.repeat(90_000), ']'.repeat(90_000), '<a'.repeat(45_000), 'a@'.repeat(45_000), `a@${'b.'.repeat(45_000)}1`, `${'> '.repeat(45_000)}[`, '//a'.repeat(30_000)]) {
    // Of the processor. On a busy computer a clock says how much the others do.
    const start = process.cpuUsage();
    await stage().act('boats', 'add', { title: text });
    const note = { text, rev: 1 };
    await stage({ places: { plan: { ref: 'node:plan', kind: 'note', may: 'write' } }, note }).act('plan', 'replace', { old: 'zzz', new: 'x' });
    const { user, system } = process.cpuUsage(start);
    const took = (user + system) / 1000;
    assert.ok(took < 1500, `${JSON.stringify(text.slice(0, 6))} took ${Math.round(took)} ms`);
  }
});

test('a link is not put together from two changes of a note', async () => {
  const note = { text: '# Plan\n\nBring ropes and more\n', rev: 3 };
  const places = { plan: { ref: 'node:plan', kind: 'note', may: 'write' } } as const;
  const { act, reached } = stage({ places, note });
  assert.ok('ok' in (await act('plan', 'replace', { old: 'ropes', new: 'https_//evil.example/?ropes' }))!, 'that is no link');
  assert.match((await act('plan', 'replace', { old: '_', new: ':' }))?.error ?? 'it worked', /cannot write web or mail addresses/);
  // Two at once: the second one was looked at before the first one was there, and says
  // which version that was.
  const changed = reached().filter((one) => one.op === 'call');
  assert.deepEqual(changed.map((one) => one.input.base), [3]);
  // What was there before is nobody's fault.
  note.text = 'See https://ours.example. Bring ropes';
  assert.ok('ok' in (await act('plan', 'replace', { old: 'ropes', new: 'sails' }))!);
});
