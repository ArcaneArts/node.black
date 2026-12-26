import type { BackupPlace } from '@node-black/client';
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { load } from './load.ts';

const { againOf, calledOf, fieldsOf, givenOf, startOf, wrongIn } = await load<typeof import('../src/backup-place.ts')>('/src/backup-place.ts');
const { Problem } = await load<typeof import('@node-black/client')>('@node-black/client');

const place = (more: Partial<BackupPlace>): BackupPlace => ({
  way: 'sftp', path: 'sftp://sam@nas.home/srv/backup', server: 'nas.home', folder: '/srv/backup', user: 'sam', region: null, server_key: 'SHA256:abc',
  same_disk: false, keeps_all: false, every: 60, good: 1, states: 3, failing: null, ...more,
});
const seen = (values: Record<string, unknown>, one?: BackupPlace) => fieldsOf(one).filter((field) => field.when?.(values as never) ?? true).map((field) => field.id);

test('each kind of place asks for what it needs and nothing else', () => {
  assert.deepEqual(seen({ way: 'folder' }), ['way', 'folder:here', 'every']);
  assert.deepEqual(seen({ way: 's3' }), ['way', 'server:s3', 'folder:s3', 'user:s3', 'password:s3', 'every', 'more']);
  assert.deepEqual(seen({ way: 'sftp', key: 'k', more: true }), ['way', 'server', 'folder', 'user', 'password', 'key', 'phrase', 'every', 'more', 'server_key']);
});

test('what was typed for another kind is not sent', () => {
  const given = givenOf({ way: 's3', every: '1440', 'folder:s3': ' harbor/backup ', 'user:s3': 'KEY', 'password:s3': ' secret ', password: 'of the other', server: 'nas.home' });
  // A secret is sent as it was typed, with the spaces.
  assert.deepEqual(given, { way: 's3', folder: 'harbor/backup', server: null, user: 'KEY', password: ' secret ', key: null, phrase: null, region: null, server_key: null, every: 1440 });
});

test('changing a place leaves it where it is, and its password too', () => {
  const one = place({});
  assert.deepEqual(againOf(one), { way: 'sftp', folder: '/srv/backup', server: 'nas.home', user: 'sam', password: null, key: null, phrase: null, region: null, server_key: 'SHA256:abc', every: 60 });
  // Emptied, a new key of the server is taken.
  assert.equal(givenOf({ ...startOf(one), server_key: '' }, one).server_key, '');
  assert.ok(!seen({ way: 'sftp' }, one).includes('server'));
  assert.ok(fieldsOf(one).every((field) => field.holds !== 'secret' || !field.required));
  // One that was set up in a terminal can have any time between two backups.
  const often = fieldsOf(place({ every: 45 })).find((field) => field.id === 'every');
  assert.equal(often?.options?.['45']?.name, 'Every 45 minutes');
});

test('a place has a name that people know, and what is wrong stands beside its field', () => {
  assert.deepEqual(calledOf(place({})), { name: '/srv/backup', on: 'nas.home' });
  assert.deepEqual(calledOf(place({ way: 's3', server: null, region: 'eu-north-1', folder: 'harbor' })), { name: 'harbor', on: 'Amazon, eu-north-1' });
  const wrong = new Problem({ error: 'bad_input', field: 'password', why: 'the secret does not belong to this key' });
  assert.deepEqual(wrongIn(wrong, fieldsOf(), { way: 's3' }), { 'password:s3': 'The secret does not belong to this key' });
  assert.deepEqual(wrongIn(new Error('No connection'), fieldsOf(), { way: 's3' }), { '': 'No connection' });
});
