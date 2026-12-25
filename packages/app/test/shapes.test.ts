import type { Entry, Holds, Kind } from '@node-black/client';
import type { PlayedDriver } from '@node-black/client/stand-in';
import assert from 'node:assert/strict';
import { type TestContext, test } from 'node:test';
import { load } from './load.ts';

const { Client, memoryKeep, refToRecord } = await load<typeof import('@node-black/client')>('@node-black/client');
const { standIn } = await load<typeof import('@node-black/client/stand-in')>('@node-black/client/stand-in');
const { addAs, dayOf, shapeOf, startOf } = await load<typeof import('../src/shapes.ts')>('/src/shapes.ts');

/** A table as it describes itself, with the columns somebody made. */
const table = (id: string, columns: Record<string, Holds>, provides: Record<string, Record<string, string>>): Kind => ({
  id, name: 'Table', backing: 'owned', sync: 'records', extensions: [], actions: [], activity: [], runners: [], notices: [], live: [], defined_by: null,
  records: [{ id: 'row', personal: false, file: null, fields: Object.entries(columns).map(([field, holds]) => ({ id: field, name: field, holds, required: false, indexed: false, worked_out: false })) }],
  provides: Object.entries(provides).map(([shape, fields]) => ({ shape, record: 'row', fields })),
} as unknown as Kind);

const TASKS = table('tasks', { title: 'text', done: 'bool', deadline: 'date', who: { many: 'user' } }, { tasks: { title: 'title', done: 'done', due: 'deadline', who: 'who' } });
const TRIPS = table('trips', { title: 'text', from: 'date', from__end: 'date', at: 'time', at__end: 'time' }, { events: { title: 'title', start: 'from', end: 'from__end' } });
const NOON = new Date(2026, 11, 24, 12, 30).getTime();

test('a moment becomes a day where days are kept, and the other way round', () => {
  assert.equal(dayOf(NOON), '2026-12-24');
  assert.equal(dayOf(startOf('2026-03-29')), '2026-03-29');
  const tasks = shapeOf(TASKS, 'tasks');
  assert.deepEqual(tasks?.write({ title: 'Ropes', done: false, due: NOON, who: 'dana', place: 'nowhere' }), { title: 'Ropes', done: false, deadline: '2026-12-24', who: ['dana'] });
  assert.deepEqual(tasks?.write({ due: null, who: [], title: undefined }), { deadline: null, who: null });
  const meetings = shapeOf({ ...TRIPS, provides: [{ shape: 'events', record: 'row', fields: { title: 'title', start: 'at', end: 'at__end' } }] }, 'events');
  assert.deepEqual(meetings?.write({ start: '2026-12-24', end: NOON }), { at: startOf('2026-12-24'), at__end: NOON });
});

test('something that ends at midnight is over on the day before', () => {
  const trips = shapeOf(TRIPS, 'events');
  assert.deepEqual(trips?.write({ start: startOf('2026-12-24'), end: startOf('2026-12-26') }), { from: '2026-12-24', from__end: '2026-12-25' });
});

test('a field that takes a day and a moment gets it the way it is', () => {
  const calendar = table('calendar', { title: 'text', start: 'any', end: 'any' }, { events: { title: 'title', start: 'start', end: 'end' } });
  const events = shapeOf(calendar, 'events');
  assert.deepEqual(events?.write({ title: 'Launch', start: NOON, end: NOON + 3_600_000 }), { title: 'Launch', start: NOON, end: NOON + 3_600_000 });
  assert.deepEqual(events?.write({ start: '2026-12-24' }), { start: '2026-12-24' });
});

test('a record is read in the words of the shape', () => {
  const tasks = shapeOf(TASKS, 'tasks');
  assert.deepEqual(tasks?.read({ kind: 'row', id: '1', fields: { title: 'Ropes', deadline: '2026-12-24', other: 1 } }), { title: 'Ropes', due: '2026-12-24' });
  assert.deepEqual([tasks?.holds('due'), tasks?.holds('nothing')], ['date', undefined]);
});

test('what is nothing of the kind has no shape', () => {
  assert.equal(shapeOf(TASKS, 'events'), undefined);
  assert.equal(shapeOf(null, 'tasks'), undefined);
});

function open(t: TestContext) {
  const played = (kind: Kind): PlayedDriver => ({ manifest: { id: kind.id, version: '0', contract: 0, kinds: [kind] } });
  const node = { id: 'plan', name: 'plan', kind: 'tasks', parent: 'api' };
  const wire = standIn({ world: (all) => ({ ...all, drivers: [...all.drivers, played(TASKS)], nodes: [...all.nodes, node] }) });
  const client = new Client({ wire, me: 'sam', keep: memoryKeep(), onProblem: () => {} });
  t.after(client.start());
  return { wire, client, plan: { ref: 'node:plan' } as Pick<Entry, 'ref'> };
}

test('a task is made from something else, and leads back to it', async (t) => {
  const { client, wire, plan } = open(t);
  const added = await addAs(client, plan, 'tasks', { title: 'Answer Noor', due: NOON }, { from: { ref: 'node:inbox#message/m1', name: 'Is the [harbor] closed?', says: 'From the mail' } });
  assert.ok(added);
  const { items } = await wire.run('query', { ref: plan.ref, query: { kind: 'row', limit: 10 } });
  assert.deepEqual(items.map((one) => one.fields), [{ title: 'Answer Noor', done: false, deadline: '2026-12-24' }]);
  assert.equal(added.ref, refToRecord(plan.ref, 'row', items[0]?.id ?? ''));
  await new Promise((done) => { setTimeout(done, 20); });
  const comments = await wire.run('comments', { ref: added.ref });
  assert.equal(comments.items[0]?.remarks[0]?.text, 'From the mail [Is the harbor closed?](node:inbox#message/m1)');
  assert.equal(await addAs(client, plan, 'events', { title: 'x' }), undefined);
});

test('without a connection nobody waits for it', async (t) => {
  const { client, wire, plan } = open(t);
  await client.ask('describe', plan);
  let stop = () => {};
  await new Promise<void>((done) => { stop = client.subscribe('describe', { ref: plan.ref }, done); });
  wire.plug(false);
  const added = await addAs(client, plan, 'tasks', { title: 'Later' });
  assert.ok(added);
  wire.plug(true);
  await new Promise((done) => { setTimeout(done, 200); });
  const { items } = await wire.run('query', { ref: plan.ref, query: { kind: 'row', limit: 10 } });
  assert.deepEqual(items.map((one) => one.fields.title), ['Later']);
  stop();
});
