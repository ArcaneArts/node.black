import assert from 'node:assert/strict';
import { test } from 'node:test';
import { standIn, THEN } from '@node-black/client/stand-in';
import { fromDate, toDate } from '../src/days.ts';
import type { Seen } from '../src/events.ts';
import { falls, withCalendars } from '../stand-in/index.ts';

const server = () => standIn({ world: (all) => withCalendars(all, { now: THEN }) });
const look = async (wire: ReturnType<typeof server>, ref = 'node:launch') =>
  (await wire.run('call', { ref, action: 'look', input: { from: '2026-12-21', to: '2026-12-28', zone: 'UTC' } })).reply as { events: Seen[]; hidden?: boolean };

test('rules fall where the real driver has them', () => {
  const on = (rule: string, start: string, most = 4) => falls(rule, fromDate(start), fromDate(start), fromDate('2032-01-01')).slice(0, most).map(toDate);
  assert.deepEqual(on('FREQ=WEEKLY;INTERVAL=2;BYDAY=TU,SU', '2026-12-22'), ['2026-12-22', '2026-12-27', '2027-01-05', '2027-01-10']);
  assert.deepEqual(on('FREQ=MONTHLY;BYDAY=-1FR', '2026-12-25'), ['2026-12-25', '2027-01-29', '2027-02-26', '2027-03-26']);
  assert.deepEqual(on('FREQ=YEARLY', '2028-02-29', 1), ['2028-02-29']);
  assert.deepEqual(on('FREQ=DAILY;COUNT=2', '2026-12-31'), ['2026-12-31', '2027-01-01']);
});

test('one, later and all', async () => {
  const wire = server();
  const act = (action: string, input: Record<string, unknown>) => wire.run('call', { ref: 'node:launch', action, on: 'standup', input });
  const seen = async () => (await look(wire)).events.filter((one) => one.id.startsWith('standup')).map((one) => `${one.key} ${new Date(Number(one.start)).toISOString().slice(8, 16)} ${one.title}`);
  await act('change', { key: '20261222', which: 'one', title: 'Long standup' });
  await act('move', { key: '20261224', which: 'later', start: '2026-12-24T10:00:00.000Z', end: '2026-12-24T10:15:00.000Z' });
  assert.deepEqual((await seen()).sort(), ['20261221 21T09:15 Standup', '20261222 22T09:15 Long standup', '20261223 23T09:15 Standup', '20261224 24T10:00 Standup', '20261225 25T10:00 Standup']);
});

test('hiding a calendar is only for whoever does it', async () => {
  const wire = server();
  await wire.run('call', { ref: 'node:launch', action: 'look_like', input: { hidden: true } });
  assert.equal((await look(wire)).hidden, true);
  wire.as('dana');
  assert.equal((await look(wire)).hidden, undefined);
});
