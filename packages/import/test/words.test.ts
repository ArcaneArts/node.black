import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { ImportPart } from '@node-black/client';
import { serviceIn, serviceOf } from '../src/known.ts';
import { chosen, howFar, listed } from '../src/words.ts';

const part = (id: string, closed = false): ImportPart => ({ id, name: id, kind: 'channel', closed, on: true, holds: [], done: 0, total: 5, made: null });

test('what a file is from, by its names', () => {
  assert.equal(serviceIn(['channels.json', 'users.json', 'general']), 'Slack');
  assert.equal(serviceIn(['dms.json', 'org_users.json']), 'Slack');
  assert.equal(serviceIn(['users.json', 'a.txt']), null);
  assert.equal(serviceIn([]), null);
  assert.equal(serviceIn(['Takeout']), 'Google');
  const id = '0123456789abcdef0123456789abcdef';
  for (const name of [`Handbook ${id}.md`, `Tasks ${id}_all.csv`, `Handbook ${id}`, 'ExportBlock-1b2c-Part-1.zip', 'Export-01234567-89ab-cdef-0123-456789abcdef']) assert.equal(serviceIn([name]), 'Notion', name);
  for (const name of ['Handbook.md', `${id}x.md`, 'Exports', 'Export.zip']) assert.equal(serviceIn([name]), null, name);
});

test('what a file is from, by how it begins', () => {
  assert.equal(serviceOf('{"id":"1","name":"Boat show","labelNames":{}}'), 'Trello');
  assert.equal(serviceOf('{"name":"package"}'), null);
  assert.equal(serviceOf('["labelNames"]'), null);
  assert.equal(serviceOf(''), null);
});

test('counts in words', () => {
  assert.equal(listed([{ what: 'channels', count: 12 }, { what: 'messages', count: 4310 }, { what: 'people', count: 38 }]), '12 channels, 4,310 messages and 38 people');
  assert.equal(listed([{ what: 'cards', count: 8 }]), '8 cards');
  assert.equal(listed([]), '');
  const with_ = (...holds: { what: string; count: number }[]) => ({ ...part('a'), holds });
  assert.equal(howFar({ done: 1200, total: 4310, parts: [with_({ what: 'messages', count: 4310 })] }), '1,200 of 4,310 messages');
  assert.equal(howFar({ done: 5, total: 12, parts: [with_({ what: 'cards', count: 8 }, { what: 'comments', count: 4 })] }), '5 of 12');
});

test('what is closed only comes along if somebody says so', () => {
  const parts = [part('a'), part('b'), part('secret', true)];
  assert.deepEqual(chosen(parts, new Set(), false).map((one) => one.id), ['a', 'b']);
  assert.deepEqual(chosen(parts, new Set(['a']), true).map((one) => one.id), ['b', 'secret']);
});
