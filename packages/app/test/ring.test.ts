import type { NoticeSettings } from '@node-black/client';
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { load } from './load.ts';

const { mayRing } = await load<typeof import('../src/call/ring.ts')>('/src/call/ring.ts');

type Settings = Parameters<typeof mayRing>[0];
const OPEN: Settings = { hours: [], until: null, nodes: [] };
/** Here, as the clock on the wall says it. The 25th of December 2026 is a Friday. */
const at = (day: number, hour: number, minute = 0) => new Date(2026, 11, day, hour, minute).getTime();
const rings = (settings: Partial<NoticeSettings>, now: number, on: readonly string[] = ['node:jo']) => mayRing({ ...OPEN, ...settings }, on, now);

test('a call rings, unless somebody wants to hear nothing right now', () => {
  assert.equal(rings({}, at(25, 12)), true);
  assert.equal(rings({ until: at(25, 13) }, at(25, 12)), false);
  assert.equal(rings({ until: at(25, 11) }, at(25, 12)), true);
});

test('quiet hours belong to the day they start on', () => {
  const night: Settings['hours'] = [{ days: ['friday'], from: 22 * 60, to: 7 * 60 }];
  assert.equal(rings({ hours: night }, at(25, 21, 59)), true);
  assert.equal(rings({ hours: night }, at(25, 22)), false);
  assert.equal(rings({ hours: night }, at(26, 6, 59)), false, 'the morning after');
  assert.equal(rings({ hours: night }, at(26, 7)), true);
  assert.equal(rings({ hours: night }, at(25, 6)), true, 'the morning before');
  const noon: Settings['hours'] = [{ days: ['friday'], from: 12 * 60, to: 13 * 60 }];
  assert.equal(rings({ hours: noon }, at(25, 12, 30)), false);
  assert.equal(rings({ hours: noon }, at(26, 12, 30)), true);
  // Any of several counts.
  assert.equal(rings({ hours: [...night, ...noon] }, at(25, 12, 30)), false);
});

test('a conversation that somebody silenced does not ring, and one that only tells less does', () => {
  const silenced = (ref: string, tell: 'mine' | 'nothing'): Partial<NoticeSettings> => ({ nodes: [{ node: { name: 'x', ref }, tell }] as NoticeSettings['nodes'] });
  assert.equal(rings(silenced('node:jo', 'nothing'), at(25, 12)), false);
  assert.equal(rings(silenced('node:chat', 'nothing'), at(25, 12), ['node:jo', 'node:chat']), false, 'the folder it is in');
  assert.equal(rings(silenced('node:jo', 'mine'), at(25, 12)), true, 'a call is about them');
  assert.equal(rings(silenced('node:lee', 'nothing'), at(25, 12)), true);
});
